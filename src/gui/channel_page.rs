use glib::{Object, clone, object::Cast, subclass::types::ObjectSubclassIsExt};
// Forward all signals from the video list.
use gtk::prelude::WidgetExt;

use crate::{
    backend::{Channel, Client},
    gspawn,
};

use super::window::Window;

gtk::glib::wrapper! {
    pub struct ChannelPage(ObjectSubclass<imp::ChannelPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::gio::ActionGroup, gtk::gio::ActionMap, gtk::Accessible, gtk::Buildable,
            gtk::ConstraintTarget;
}

const LOAD_COUNT: usize = 10;

/// Names of the tabs in the view stack.
const TAB_VIDEOS: &str = "videos";
const TAB_SHORTS: &str = "shorts";
const TAB_LIVE: &str = "live";
const TAB_PLAYLISTS: &str = "playlists";
const TAB_POSTS: &str = "posts";
const TAB_ABOUT: &str = "about";

impl ChannelPage {
    pub fn new(channel: &Channel, client: &Client) -> Self {
        Object::builder::<Self>()
            .property("client", client)
            .property("channel", channel)
            .build()
    }

    pub fn reload(&self) {
        let Some(channel) = self.channel() else {
            return;
        };
        self.imp().reset_tabs(&channel);

        let client = self.client();
        // Load additional data
        gspawn!(clone!(
            #[weak]
            client,
            #[weak]
            channel,
            #[weak(rename_to = s)]
            self,
            async move {
                let result = client.populate_channel_information(&channel.id()).await;
                if let Err(e) = result {
                    log::error!("Failed to populate channel information: {e}");
                    s.window().display_error(
                        gettextrs::gettext("Failed to load channel data"),
                        Box::new(e),
                    );
                }
            }
        ));

        self.imp().load_visible_tab();
    }

    fn window(&self) -> Window {
        self.root().unwrap().dynamic_cast().unwrap()
    }
}

pub mod imp {
    use std::cell::Cell;
    use std::cell::RefCell;
    use std::collections::HashSet;

    use adw::MultiLayoutView;
    use adw::prelude::*;
    use adw::subclass::bin::BinImpl;
    use gdk::gio::SimpleAction;
    use gdk::gio::SimpleActionGroup;
    use glib::Properties;
    use glib::clone;
    use glib::subclass::InitializingObject;
    use glib::subclass::Signal;
    use gtk::Button;
    use gtk::CompositeTemplate;
    use gtk::Label;
    use gtk::glib;
    use gtk::subclass::prelude::*;
    use std::sync::LazyLock;

    use super::{
        LOAD_COUNT, TAB_ABOUT, TAB_LIVE, TAB_PLAYLISTS, TAB_POSTS, TAB_SHORTS, TAB_VIDEOS,
    };
    use crate::backend::Channel;
    use crate::backend::Client;
    use crate::backend::PlayType;
    use crate::backend::Video;
    use crate::backend::VideoFetcherStream;
    use crate::gspawn;
    use crate::gui::utility::Utility;
    use crate::gui::video_list::VideoList;

    #[derive(CompositeTemplate, Default, Properties)]
    #[template(resource = "/ui/channel_page.ui")]
    #[properties(wrapper_type = super::ChannelPage)]
    pub struct ChannelPage {
        #[template_child]
        box_main_area: TemplateChild<gtk::Box>,
        #[template_child]
        label_author: TemplateChild<Label>,
        #[template_child]
        button_subscribe: TemplateChild<Button>,
        #[template_child]
        multi_layout_view: TemplateChild<MultiLayoutView>,

        #[template_child]
        tab_stack: TemplateChild<adw::ViewStack>,
        #[template_child]
        video_list: TemplateChild<VideoList>,
        #[template_child]
        video_list_shorts: TemplateChild<VideoList>,
        #[template_child]
        video_list_live: TemplateChild<VideoList>,
        #[template_child]
        video_list_playlist: TemplateChild<VideoList>,
        #[template_child]
        playlists_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        playlists_state: TemplateChild<gtk::Stack>,
        #[template_child]
        playlists_box: TemplateChild<gtk::FlowBox>,
        #[template_child]
        playlist_title: TemplateChild<Label>,
        #[template_child]
        about_stats: TemplateChild<gtk::ListBox>,
        #[template_child]
        about_links: TemplateChild<gtk::ListBox>,
        #[template_child]
        posts_state: TemplateChild<gtk::Stack>,
        #[template_child]
        posts_box: TemplateChild<gtk::Box>,
        #[template_child]
        posts_spinner: TemplateChild<adw::Spinner>,

        #[property(get, set = Self::set_channel, nullable)]
        channel: RefCell<Option<Channel>>,

        #[property(get, set)]
        show_sidebar_visible: Cell<bool>,
        #[property(get, set)]
        primary_menu_visible: Cell<bool>,
        #[property(get, set = Self::set_compact)]
        compact: Cell<bool>,

        #[property(get, set)]
        model: RefCell<VideoFetcherStream>,
        #[property(get, set)]
        shorts_model: RefCell<VideoFetcherStream>,
        #[property(get, set)]
        live_model: RefCell<VideoFetcherStream>,
        #[property(get, set)]
        playlist_model: RefCell<VideoFetcherStream>,

        #[property(get, set)]
        client: RefCell<Client>,

        /// Tabs whose content was already requested since the last reload.
        loaded_tabs: RefCell<HashSet<&'static str>>,
        /// Playlists in the order of the children of `playlists_box`.
        playlists: RefCell<Vec<pcore::Playlist>>,
        /// Incremented on each reload to ignore results of requests from before.
        generation: Cell<u64>,
        /// Token to load further posts, [None] if all are loaded.
        posts_next: RefCell<Option<pcore::PostContinuation>>,
        posts_loading: Cell<bool>,
    }

    impl ChannelPage {
        fn set_compact(&self, compact: bool) {
            self.compact.set(compact);

            if compact {
                self.multi_layout_view.set_layout_name("compact");
            } else {
                self.multi_layout_view.set_layout_name("wide");
            }
        }

        // Recommended syntax is ugly and the item will be moved to `pedantic` soon.
        #[allow(clippy::assigning_clones)]
        fn set_channel(&self, channel: Option<Channel>) {
            *self.channel.borrow_mut() = channel.clone();
            self.obj().reload();
        }

        /// Forget the content of all tabs, e.g. when reloading.
        pub(super) fn reset_tabs(&self, channel: &Channel) {
            let obj = self.obj();
            self.generation.set(self.generation.get() + 1);
            self.loaded_tabs.borrow_mut().clear();

            obj.set_model(VideoFetcherStream::default());
            obj.set_shorts_model(VideoFetcherStream::default());
            obj.set_live_model(VideoFetcherStream::default());
            obj.set_playlist_model(VideoFetcherStream::default());

            self.playlists.borrow_mut().clear();
            self.playlists_box.remove_all();
            self.playlists_stack.set_visible_child_name("list");
            self.playlists_state.set_visible_child_name("loading");

            self.about_stats.remove_all();
            self.about_stats.set_visible(false);
            self.about_links.remove_all();
            self.about_links.set_visible(false);

            while let Some(child) = self.posts_box.first_child() {
                self.posts_box.remove(&child);
            }
            self.posts_next.replace(None);
            self.posts_loading.set(false);
            self.posts_spinner.set_visible(false);
            self.posts_state.set_visible_child_name("loading");

            // Only YouTube channels have these tabs.
            let is_youtube = channel.platform() == "youtube";
            for name in [TAB_SHORTS, TAB_LIVE, TAB_PLAYLISTS, TAB_POSTS] {
                if let Some(child) = self.tab_stack.child_by_name(name) {
                    self.tab_stack.page(&child).set_visible(is_youtube);
                }
            }
            if !is_youtube
                && self
                    .tab_stack
                    .visible_child_name()
                    .is_some_and(|n| n != TAB_VIDEOS && n != TAB_ABOUT)
            {
                self.tab_stack.set_visible_child_name(TAB_VIDEOS);
            }
        }

        /// Load the content of the visible tab if it was not loaded yet.
        pub(super) fn load_visible_tab(&self) {
            let Some(name) = self.tab_stack.visible_child_name() else {
                return;
            };
            let tab: &'static str = match name.as_str() {
                TAB_VIDEOS => TAB_VIDEOS,
                TAB_SHORTS => TAB_SHORTS,
                TAB_LIVE => TAB_LIVE,
                TAB_PLAYLISTS => TAB_PLAYLISTS,
                TAB_POSTS => TAB_POSTS,
                TAB_ABOUT => TAB_ABOUT,
                _ => return,
            };
            if !self.loaded_tabs.borrow_mut().insert(tab) {
                return;
            }
            let Some(channel) = self.obj().channel() else {
                return;
            };
            match tab {
                TAB_VIDEOS => self.load_videos(channel, pcore::ChannelTab::Videos),
                TAB_SHORTS => self.load_videos(channel, pcore::ChannelTab::Shorts),
                TAB_LIVE => self.load_videos(channel, pcore::ChannelTab::Live),
                TAB_PLAYLISTS => self.load_playlists(channel),
                TAB_POSTS => self.load_posts(channel, None),
                _ => self.load_about(channel),
            }
        }

        fn load_videos(&self, channel: Channel, tab: pcore::ChannelTab) {
            let obj = self.obj();
            let generation = self.generation.get();
            gspawn!(clone!(
                #[weak]
                obj,
                async move {
                    let videos = obj.client().channel_tab_videos(&channel.id(), tab).await;
                    if obj.imp().generation.get() != generation {
                        return;
                    }
                    videos.load_more(LOAD_COUNT);
                    match tab {
                        pcore::ChannelTab::Videos => obj.set_model(videos),
                        pcore::ChannelTab::Shorts => obj.set_shorts_model(videos),
                        pcore::ChannelTab::Live => obj.set_live_model(videos),
                    }
                }
            ));
        }

        fn load_playlists(&self, channel: Channel) {
            let obj = self.obj();
            let generation = self.generation.get();
            gspawn!(clone!(
                #[weak]
                obj,
                async move {
                    let result = obj.client().channel_playlists(&channel.id()).await;
                    let imp = obj.imp();
                    if imp.generation.get() != generation {
                        return;
                    }
                    let playlists = match result {
                        Ok(playlists) => playlists,
                        Err(e) => {
                            log::error!("Failed to load playlists: {e}");
                            imp.playlists_state.set_visible_child_name("empty");
                            obj.window().display_error(
                                gettextrs::gettext("Failed to load playlists"),
                                Box::new(e),
                            );
                            return;
                        }
                    };
                    imp.playlists_state
                        .set_visible_child_name(if playlists.is_empty() {
                            "empty"
                        } else {
                            "list"
                        });
                    for playlist in &playlists {
                        imp.playlists_box.append(&imp.playlist_card(playlist));
                    }
                    *imp.playlists.borrow_mut() = playlists;
                }
            ));
        }

        /// A card showing the thumbnail, name and video count of a playlist.
        fn playlist_card(&self, playlist: &pcore::Playlist) -> gtk::Widget {
            let picture = gtk::Picture::builder()
                .content_fit(gtk::ContentFit::Cover)
                .height_request(135)
                .width_request(240)
                .build();
            picture.add_css_class("card");

            let overlay = gtk::Overlay::builder().child(&picture).build();
            if let Some(count) = playlist.video_count {
                let label = Label::new(Some(
                    &gettextrs::ngettext("{} video", "{} videos", count as u32)
                        .replace("{}", &count.to_string()),
                ));
                label.set_halign(gtk::Align::End);
                label.set_valign(gtk::Align::End);
                label.set_margin_end(6);
                label.set_margin_bottom(6);
                label.add_css_class("osd");
                label.add_css_class("caption");
                overlay.add_overlay(&label);
            }

            let title = Label::builder()
                .label(&playlist.name)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .lines(2)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .xalign(0.0)
                .build();
            title.add_css_class("heading");

            let card = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(6)
                .build();
            card.append(&overlay);
            card.append(&title);
            card.set_tooltip_text(Some(&playlist.name));

            if let Some(url) = playlist.thumbnail.clone() {
                let client = self.obj().client();
                gspawn!(clone!(
                    #[weak]
                    picture,
                    async move {
                        if let Some(pixbuf) = client.image_for_url(url).await {
                            picture.set_paintable(Some(&gdk::Texture::for_pixbuf(&pixbuf)));
                        }
                    }
                ));
            }

            card.upcast()
        }

        fn open_playlist(&self, playlist: &pcore::Playlist) {
            let obj = self.obj();
            let Some(channel) = obj.channel() else {
                return;
            };
            self.playlist_title.set_label(&playlist.name);
            obj.set_playlist_model(VideoFetcherStream::default());
            self.playlists_stack.set_visible_child_name("videos");

            let playlist_id = playlist.id.clone();
            let generation = self.generation.get();
            gspawn!(clone!(
                #[weak]
                obj,
                async move {
                    let videos = obj
                        .client()
                        .playlist_videos(&playlist_id, &channel.id())
                        .await;
                    if obj.imp().generation.get() != generation {
                        return;
                    }
                    videos.load_more(LOAD_COUNT);
                    obj.set_playlist_model(videos);
                }
            ));
        }

        /// Load the first page of posts, or the next one if `continuation` is given.
        fn load_posts(&self, channel: Channel, continuation: Option<pcore::PostContinuation>) {
            if self.posts_loading.replace(true) {
                return;
            }
            let obj = self.obj();
            let generation = self.generation.get();
            if continuation.is_some() {
                self.posts_spinner.set_visible(true);
            }
            gspawn!(clone!(
                #[weak]
                obj,
                async move {
                    let client = obj.client();
                    let result = match &continuation {
                        Some(c) => client.channel_posts_continuation(c).await,
                        None => client.channel_posts(&channel.id()).await,
                    };
                    let imp = obj.imp();
                    if imp.generation.get() != generation {
                        return;
                    }
                    imp.posts_loading.set(false);
                    imp.posts_spinner.set_visible(false);
                    let page = match result {
                        Ok(page) => page,
                        Err(e) => {
                            log::error!("Failed to load posts: {e}");
                            if continuation.is_none() {
                                imp.posts_state.set_visible_child_name("empty");
                            }
                            obj.window().display_error(
                                gettextrs::gettext("Failed to load posts"),
                                Box::new(e),
                            );
                            return;
                        }
                    };
                    for post in page.posts {
                        imp.posts_box.append(&imp.post_card(post));
                    }
                    imp.posts_state.set_visible_child_name(
                        if imp.posts_box.first_child().is_some() {
                            "list"
                        } else {
                            "empty"
                        },
                    );
                    imp.posts_next.replace(page.next);
                }
            ));
        }

        /// A card showing a post with its date, likes, text and attachments.
        fn post_card(&self, post: pcore::Post) -> gtk::Widget {
            let card = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(8)
                .build();
            card.add_css_class("card");
            let inner = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(8)
                .margin_top(12)
                .margin_bottom(12)
                .margin_start(12)
                .margin_end(12)
                .build();
            card.append(&inner);

            let mut info = post
                .published
                .map(|d| Utility::format_date_human(&d))
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| post.published_text.clone());
            if let Some(likes) = post.likes {
                info.push_str(" · 👍 ");
                info.push_str(&format_number(likes));
            }
            let info_label = Label::builder().label(info).xalign(0.0).build();
            info_label.add_css_class("dimmed");
            info_label.add_css_class("caption");
            inner.append(&info_label);

            if !post.text.trim().is_empty() {
                // Links are only recognized after whitespace.
                let markup = Utility::format_description(Some(&format!(" {}", post.text)))
                    .unwrap_or_default();
                let text = Label::builder()
                    .label(markup.strip_prefix(' ').unwrap_or(&markup))
                    .use_markup(true)
                    .wrap(true)
                    .wrap_mode(gtk::pango::WrapMode::WordChar)
                    .selectable(true)
                    .xalign(0.0)
                    .build();
                inner.append(&text);
            }

            if !post.images.is_empty() {
                let single = post.images.len() == 1;
                let images = gtk::FlowBox::builder()
                    .selection_mode(gtk::SelectionMode::None)
                    .homogeneous(true)
                    .max_children_per_line(if single { 1 } else { 2 })
                    .column_spacing(6)
                    .row_spacing(6)
                    .build();
                for url in post.images {
                    let picture = gtk::Picture::builder()
                        .content_fit(gtk::ContentFit::Contain)
                        .height_request(if single { 300 } else { 200 })
                        .build();
                    images.append(&picture);
                    self.load_picture(&picture, url);
                }
                inner.append(&images);
            }

            if let Some(video) = post.video {
                inner.append(&self.post_video(video));
            }

            if let Some(poll) = post.poll {
                let list = gtk::ListBox::builder()
                    .selection_mode(gtk::SelectionMode::None)
                    .build();
                list.add_css_class("boxed-list");
                for choice in poll.choices {
                    list.append(
                        &adw::ActionRow::builder()
                            .title(choice)
                            .use_markup(false)
                            .build(),
                    );
                }
                inner.append(&list);
                if let Some(votes) = poll.votes {
                    let label = Label::builder()
                        .label(
                            gettextrs::ngettext("{} vote", "{} votes", votes as u32)
                                .replace("{}", &format_number(votes)),
                        )
                        .xalign(0.0)
                        .build();
                    label.add_css_class("dimmed");
                    label.add_css_class("caption");
                    inner.append(&label);
                }
            }

            card.upcast()
        }

        /// A button with thumbnail and title of a video attached to a post, which plays it.
        fn post_video(&self, video: pcore::Video) -> gtk::Widget {
            let thumbnail_url = video.thumbnail.clone();
            let title = video.title.clone();
            let video = self.obj().client().video_from_core(video);

            let picture = gtk::Picture::builder()
                .content_fit(gtk::ContentFit::Cover)
                .width_request(160)
                .height_request(90)
                .build();
            picture.add_css_class("card");
            if let Some(url) = thumbnail_url {
                self.load_picture(&picture, url);
            }
            let label = Label::builder()
                .label(title)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .lines(3)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .xalign(0.0)
                .hexpand(true)
                .build();
            label.add_css_class("heading");
            let content = gtk::Box::builder().spacing(12).build();
            content.append(&picture);
            content.append(&label);

            let button = Button::builder().child(&content).build();
            button.add_css_class("flat");
            let obj = self.obj();
            button.connect_clicked(clone!(
                #[weak]
                obj,
                move |_| {
                    obj.emit_by_name::<()>("play-video", &[&video, &PlayType::Default]);
                }
            ));
            button.upcast()
        }

        fn load_picture(&self, picture: &gtk::Picture, url: url::Url) {
            let client = self.obj().client();
            gspawn!(clone!(
                #[weak]
                picture,
                async move {
                    if let Some(pixbuf) = client.image_for_url(url).await {
                        picture.set_paintable(Some(&gdk::Texture::for_pixbuf(&pixbuf)));
                    }
                }
            ));
        }

        fn load_about(&self, channel: Channel) {
            let obj = self.obj();
            let generation = self.generation.get();
            gspawn!(clone!(
                #[weak]
                obj,
                async move {
                    let result = obj.client().channel_about(&channel.id()).await;
                    let imp = obj.imp();
                    if imp.generation.get() != generation {
                        return;
                    }
                    match result {
                        Ok(about) => imp.show_about(&about),
                        // The description is still shown; it is part of the channel information.
                        Err(e) => log::warn!("Failed to load channel about information: {e}"),
                    }
                }
            ));
        }

        fn show_about(&self, about: &pcore::ChannelAbout) {
            let stat_row = |title: String, value: String| {
                let row = adw::ActionRow::builder()
                    .title(title)
                    .subtitle(value)
                    .use_markup(false)
                    .build();
                row.add_css_class("property");
                row.set_subtitle_selectable(true);
                row
            };

            if let Some(count) = about.video_count {
                self.about_stats.append(&stat_row(
                    gettextrs::gettext("Videos"),
                    format_number(count),
                ));
            }
            if let Some(count) = about.view_count {
                self.about_stats
                    .append(&stat_row(gettextrs::gettext("Views"), format_number(count)));
            }
            if let Some(created) = about.created {
                let date = created
                    .and_hms_opt(12, 0, 0)
                    .map(|d| d.and_utc())
                    .map(|d| Utility::format_date_long(&d))
                    .unwrap_or_default();
                self.about_stats
                    .append(&stat_row(gettextrs::gettext("Joined"), date));
            }
            if let Some(country) = &about.country {
                self.about_stats
                    .append(&stat_row(gettextrs::gettext("Country"), country.clone()));
            }
            self.about_stats
                .set_visible(self.about_stats.first_child().is_some());

            for (title, url) in &about.links {
                let row = adw::ActionRow::builder()
                    .title(title)
                    .subtitle(url)
                    .use_markup(false)
                    .build();
                self.about_links.append(&row);
                // Only open web links, never local files or other URI handlers.
                let is_web_link = url::Url::parse(url)
                    .is_ok_and(|u| u.scheme() == "http" || u.scheme() == "https");
                if !is_web_link {
                    row.set_subtitle_selectable(true);
                    continue;
                }
                row.set_activatable(true);
                row.set_tooltip_text(Some(url));
                row.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
                let url = url.clone();
                row.connect_activated(move |row| {
                    let launcher = gtk::UriLauncher::new(&url);
                    let window = row.root().and_downcast::<gtk::Window>();
                    launcher.launch(window.as_ref(), gdk::gio::Cancellable::NONE, |result| {
                        if let Err(e) = result {
                            log::error!("Failed to open link: {e}");
                        }
                    });
                });
            }
            self.about_links.set_visible(!about.links.is_empty());
        }

        fn setup(&self) {
            let obj = self.obj();

            // Forward all signals from the video lists.
            let lists = [
                self.video_list.get(),
                self.video_list_shorts.get(),
                self.video_list_live.get(),
                self.video_list_playlist.get(),
            ];
            for list in lists {
                for signal in Self::signals() {
                    let name = signal.name();
                    list.connect_local(
                        name,
                        false,
                        clone!(
                            #[weak]
                            obj,
                            #[upgrade_or_default]
                            move |vals| {
                                // Argument 0 is the video list; strip that out.
                                obj.emit_by_name_with_values(name, &vals[1..]);
                                None
                            }
                        ),
                    );
                }
            }

            self.tab_stack.connect_visible_child_name_notify(clone!(
                #[weak]
                obj,
                move |_| obj.imp().load_visible_tab()
            ));
        }

        fn add_actions(&self) {
            let obj = self.obj();
            let action_reload = SimpleAction::new("reload", None);
            action_reload.connect_activate(clone!(
                #[weak]
                obj,
                move |_, _| {
                    obj.reload();
                }
            ));

            let actions = SimpleActionGroup::new();
            obj.insert_action_group("channel-page", Some(&actions));
            actions.add_action(&action_reload);
        }
    }

    /// Format a number with thousands separators of the current locale, e.g. `1.234.567`.
    fn format_number(n: u64) -> String {
        // Translators: The separator between groups of thousands in large numbers.
        let separator = gettextrs::pgettext("thousands separator", ",");
        let digits = n.to_string();
        let mut result = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                result.push_str(&separator);
            }
            result.push(c);
        }
        result
    }

    #[gtk::template_callbacks]
    impl ChannelPage {
        #[template_callback(function)]
        fn refresh_button_visible_child_name(loading: bool) -> &'static str {
            if loading { "spinner" } else { "button" }
        }

        #[template_callback(function)]
        fn has_text(text: Option<&str>) -> bool {
            text.is_some_and(|t| !t.trim().is_empty())
        }

        #[template_callback]
        fn subscribe_label(&self, subscribed: bool) -> String {
            if subscribed {
                self.button_subscribe.remove_css_class("suggested-action");
                gettextrs::gettext("Unsubscribe")
            } else {
                self.button_subscribe.add_css_class("suggested-action");
                gettextrs::gettext("Subscribe")
            }
        }

        #[template_callback]
        fn playlist_activated(&self, child: &gtk::FlowBoxChild) {
            let playlist = self.playlists.borrow().get(child.index() as usize).cloned();
            if let Some(playlist) = playlist {
                self.open_playlist(&playlist);
            }
        }

        #[template_callback]
        fn posts_edge_reached(&self, position: gtk::PositionType) {
            if position != gtk::PositionType::Bottom {
                return;
            }
            let next = self.posts_next.borrow().clone();
            if let (Some(next), Some(channel)) = (next, self.obj().channel()) {
                self.load_posts(channel, Some(next));
            }
        }

        #[template_callback]
        fn show_playlist_list(&self) {
            self.playlists_stack.set_visible_child_name("list");
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ChannelPage {
        const NAME: &'static str = "TFChannelPage";
        type Type = super::ChannelPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            Self::bind_template(klass);
            Self::bind_template_callbacks(klass);
            Utility::bind_template_callbacks(klass);
        }

        fn instance_init(obj: &InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for ChannelPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.setup();
            self.add_actions();
        }

        fn signals() -> &'static [Signal] {
            static SIGNALS: LazyLock<Vec<Signal>> = LazyLock::new(|| {
                vec![
                    Signal::builder("play-video")
                        .param_types([Video::static_type(), PlayType::static_type()])
                        .build(),
                    Signal::builder("copy-video-url")
                        .param_types([Video::static_type()])
                        .build(),
                    Signal::builder("download")
                        .param_types([Video::static_type()])
                        .build(),
                    Signal::builder("remove-downloaded")
                        .param_types([Video::static_type()])
                        .build(),
                ]
            });
            SIGNALS.as_ref()
        }
    }

    impl WidgetImpl for ChannelPage {
        fn grab_focus(&self) -> bool {
            self.label_author.select_region(0, 0);
            self.box_main_area.grab_focus()
        }
    }

    impl BinImpl for ChannelPage {}
}
