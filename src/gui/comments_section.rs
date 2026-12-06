use glib::{Object, clone, subclass::types::ObjectSubclassIsExt};
use gtk::prelude::*;

use crate::gspawn;
use crate::gui::utility::Utility;

gtk::glib::wrapper! {
    /// Read-only list of the comments to a video, loaded on demand.
    pub struct CommentsSection(ObjectSubclass<imp::CommentsSection>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl Default for CommentsSection {
    fn default() -> Self {
        Object::builder().build()
    }
}

impl CommentsSection {
    fn order(&self) -> pcore::CommentOrder {
        match self.imp().order_toggle.active_name().as_deref() {
            Some("newest") => pcore::CommentOrder::Newest,
            _ => pcore::CommentOrder::Top,
        }
    }

    /// Reset the section, e.g. because another video is displayed.
    fn reset(&self) {
        let imp = self.imp();
        imp.generation.set(imp.generation.get() + 1);
        imp.next.replace(None);
        while let Some(child) = imp.list.first_child() {
            imp.list.remove(&child);
        }
        imp.load_button.set_visible(true);
        imp.order_toggle.set_visible(false);
        imp.count_label.set_visible(false);
        imp.more_button.set_visible(false);
        imp.spinner.set_visible(false);
        imp.status_label.set_visible(false);
    }

    /// Load the first page of comments in the selected order, replacing any comments shown.
    fn load(&self) {
        let Some(video) = self.video() else {
            log::warn!("Cannot load comments without a video");
            return;
        };
        log::debug!("Loading comments for {:?}", video.id());
        self.reset();
        let imp = self.imp();
        imp.load_button.set_visible(false);
        imp.order_toggle.set_visible(true);
        imp.spinner.set_visible(true);

        let generation = imp.generation.get();
        let order = self.order();
        let client = self.client();
        gspawn!(clone!(
            #[weak(rename_to = obj)]
            self,
            async move {
                let result = client.comments(&video.id(), order).await;
                obj.show_page(generation, result);
            }
        ));
    }

    fn load_more(&self) {
        let imp = self.imp();
        let Some(next) = imp.next.borrow().clone() else {
            return;
        };
        imp.more_button.set_visible(false);
        imp.spinner.set_visible(true);

        let generation = imp.generation.get();
        let client = self.client();
        gspawn!(clone!(
            #[weak(rename_to = obj)]
            self,
            async move {
                let result = client.comments_continuation(&next).await;
                obj.show_page(generation, result);
            }
        ));
    }

    fn show_page(&self, generation: u32, result: Result<pcore::CommentPage, pcore::Error>) {
        let imp = self.imp();
        if generation != imp.generation.get() {
            // Outdated result, e.g. the order was changed in the meantime.
            return;
        }
        imp.spinner.set_visible(false);
        log::debug!(
            "Loaded comments: {:?}",
            result.as_ref().map(|p| p.comments.len())
        );

        let page = match result {
            Ok(page) => page,
            Err(pcore::Error::UnsupportedOperation(_)) => {
                imp.status_label.set_label(&gettextrs::gettext(
                    "Comments are not available for this video",
                ));
                imp.status_label.set_visible(true);
                return;
            }
            Err(e) => {
                log::error!("Failed to load comments: {e}");
                imp.status_label
                    .set_label(&gettextrs::gettext("Failed to load comments"));
                imp.status_label.set_visible(true);
                imp.more_button.set_visible(imp.next.borrow().is_some());
                return;
            }
        };

        if let Some(count) = page.count {
            imp.count_label
                .set_label(&Utility::format_number_compact(count));
            imp.count_label.set_visible(true);
        }
        if page.comments.is_empty() && imp.list.first_child().is_none() {
            imp.status_label
                .set_label(&gettextrs::gettext("No comments"));
            imp.status_label.set_visible(true);
        }
        for comment in page.comments {
            imp.list.append(&self.comment_widget(comment));
        }
        imp.more_button.set_visible(page.next.is_some());
        imp.next.replace(page.next);
    }

    fn comment_widget(&self, comment: pcore::Comment) -> gtk::Widget {
        let card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .css_classes(["card", "comment"])
            .build();
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        card.append(&content);

        // Header: author, badges and date.
        let header = gtk::Box::builder().spacing(8).build();
        let author_name = comment
            .author
            .as_ref()
            .map(|a| a.name.clone())
            .unwrap_or_else(|| gettextrs::gettext("Unknown"));
        // Only the initials are shown, such that no additional requests for avatars are needed.
        header.append(&adw::Avatar::new(24, Some(&author_name), true));
        let author_label = gtk::Label::builder()
            .label(&author_name)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["heading"])
            .build();
        if comment.by_uploader {
            author_label.add_css_class("accent");
            author_label.set_tooltip_text(Some(&gettextrs::gettext("Uploader")));
        }
        header.append(&author_label);
        if comment.pinned {
            header.append(
                &gtk::Image::builder()
                    .icon_name("view-pin-symbolic")
                    .tooltip_text(gettextrs::gettext("Pinned"))
                    .css_classes(["dimmed"])
                    .build(),
            );
        }
        let date_label = gtk::Label::builder()
            .hexpand(true)
            .xalign(0.0)
            .css_classes(["caption", "dimmed"])
            .build();
        if let Some(uploaded) = comment.uploaded {
            date_label.set_label(&Utility::format_date_human(&uploaded));
        }
        header.append(&date_label);
        content.append(&header);

        // The comment itself.
        content.append(
            &gtk::Label::builder()
                .label(Utility::format_text_with_links(&comment.text))
                .use_markup(true)
                .selectable(true)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .xalign(0.0)
                .halign(gtk::Align::Start)
                .build(),
        );

        // Footer: likes, heart and replies.
        let footer = gtk::Box::builder()
            .spacing(12)
            .css_classes(["dimmed"])
            .build();
        if let Some(likes) = comment.likes.filter(|l| *l > 0) {
            let likes_box = gtk::Box::builder().spacing(6).build();
            likes_box.append(&gtk::Image::from_icon_name("thumbs-up-symbolic"));
            likes_box.append(
                &gtk::Label::builder()
                    .label(Utility::format_number_compact(likes))
                    .css_classes(["caption"])
                    .build(),
            );
            footer.append(&likes_box);
        }
        if comment.hearted {
            footer.append(
                &gtk::Image::builder()
                    .icon_name("emote-love-symbolic")
                    .tooltip_text(gettextrs::gettext("Liked by the uploader"))
                    .build(),
            );
        }
        content.append(&footer);

        if let Some(replies) = comment.replies {
            let replies_list = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(6)
                .margin_start(24)
                .visible(false)
                .build();
            let replies_button = gtk::Button::builder()
                .label(
                    gettextrs::ngettext("{} Reply", "{} Replies", comment.reply_count as u32)
                        .replace("{}", &Utility::format_number_compact(comment.reply_count)),
                )
                .halign(gtk::Align::Start)
                .css_classes(["flat"])
                .build();
            replies_button.connect_clicked(clone!(
                #[weak(rename_to = obj)]
                self,
                #[weak]
                replies_list,
                move |button| {
                    if replies_list.first_child().is_some() {
                        // Already loaded, only toggle the visibility.
                        replies_list.set_visible(!replies_list.is_visible());
                        return;
                    }
                    button.set_sensitive(false);
                    obj.load_replies(replies.clone(), replies_list.clone(), button.clone());
                }
            ));
            content.append(&replies_button);
            content.append(&replies_list);
        }

        card.upcast()
    }

    /// Load (a page of) the replies to a comment into `list`.
    fn load_replies(
        &self,
        continuation: pcore::CommentContinuation,
        list: gtk::Box,
        button: gtk::Button,
    ) {
        let client = self.client();
        gspawn!(clone!(
            #[weak(rename_to = obj)]
            self,
            async move {
                let result = client.comments_continuation(&continuation).await;
                button.set_sensitive(true);
                let page = match result {
                    Ok(page) => page,
                    Err(e) => {
                        log::error!("Failed to load comment replies: {e}");
                        button.set_label(&gettextrs::gettext("Failed to load replies"));
                        return;
                    }
                };
                for reply in page.comments {
                    list.append(&obj.comment_widget(reply));
                }
                list.set_visible(true);
                if let Some(next) = page.next {
                    let more = gtk::Button::builder()
                        .label(gettextrs::gettext("More Replies"))
                        .halign(gtk::Align::Start)
                        .css_classes(["flat"])
                        .build();
                    more.connect_clicked(clone!(
                        #[weak]
                        obj,
                        #[weak]
                        list,
                        move |more| {
                            more.set_sensitive(false);
                            obj.load_replies(next.clone(), list.clone(), more.clone());
                            list.remove(more);
                        }
                    ));
                    list.append(&more);
                }
            }
        ));
    }
}

pub mod imp {
    use std::cell::{Cell, RefCell};

    use glib::Properties;
    use glib::clone;
    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;

    use crate::backend::{Client, Video};

    #[derive(Properties, Default)]
    #[properties(wrapper_type = super::CommentsSection)]
    pub struct CommentsSection {
        #[property(get, set = Self::set_video, nullable)]
        video: RefCell<Option<Video>>,
        #[property(get, set)]
        client: RefCell<Client>,

        pub(super) order_toggle: adw::ToggleGroup,
        pub(super) count_label: gtk::Label,
        pub(super) load_button: gtk::Button,
        pub(super) list: gtk::Box,
        pub(super) spinner: adw::Spinner,
        pub(super) status_label: gtk::Label,
        pub(super) more_button: gtk::Button,

        /// The continuation of the comments shown.
        pub(super) next: RefCell<Option<pcore::CommentContinuation>>,
        /// Incremented whenever the comments shown are reset, used to drop outdated results.
        pub(super) generation: Cell<u32>,
    }

    impl CommentsSection {
        fn set_video(&self, video: Option<Video>) {
            let changed = *self.video.borrow() != video;
            self.video.replace(video);
            if changed {
                self.obj().reset();
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for CommentsSection {
        const NAME: &'static str = "TFCommentsSection";
        type Type = super::CommentsSection;
        type ParentType = gtk::Box;
    }

    #[glib::derived_properties]
    impl ObjectImpl for CommentsSection {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.set_orientation(gtk::Orientation::Vertical);
            obj.set_spacing(12);

            let header = gtk::Box::builder().spacing(12).build();
            header.append(
                &gtk::Label::builder()
                    .label(gettextrs::gettext("Comments"))
                    .css_classes(["title-4"])
                    .build(),
            );
            self.count_label.add_css_class("dimmed");
            self.count_label.set_hexpand(true);
            self.count_label.set_xalign(0.0);
            header.append(&self.count_label);

            for (name, label) in [
                ("top", gettextrs::gettext("Top")),
                ("newest", gettextrs::gettext("Newest")),
            ] {
                self.order_toggle
                    .add(adw::Toggle::builder().name(name).label(label).build());
            }
            self.order_toggle.set_active_name(Some("top"));
            self.order_toggle.set_halign(gtk::Align::End);
            self.order_toggle.set_hexpand(true);
            self.order_toggle.connect_active_name_notify(clone!(
                #[weak]
                obj,
                move |_| {
                    if !obj.imp().load_button.is_visible() {
                        obj.load();
                    }
                }
            ));
            header.append(&self.order_toggle);
            obj.append(&header);

            self.load_button
                .set_label(&gettextrs::gettext("Show Comments"));
            self.load_button.add_css_class("pill");
            self.load_button.set_halign(gtk::Align::Center);
            self.load_button.connect_clicked(clone!(
                #[weak]
                obj,
                move |_| obj.load()
            ));
            obj.append(&self.load_button);

            self.list.set_orientation(gtk::Orientation::Vertical);
            self.list.set_spacing(6);
            obj.append(&self.list);

            self.spinner.set_height_request(32);
            obj.append(&self.spinner);

            self.status_label.add_css_class("dimmed");
            self.status_label.set_wrap(true);
            obj.append(&self.status_label);

            self.more_button
                .set_label(&gettextrs::gettext("Load More Comments"));
            self.more_button.add_css_class("pill");
            self.more_button.set_halign(gtk::Align::Center);
            self.more_button.connect_clicked(clone!(
                #[weak]
                obj,
                move |_| obj.load_more()
            ));
            obj.append(&self.more_button);

            obj.reset();

            // Load the comments as soon as they are shown.
            obj.connect_visible_notify(|obj| {
                if obj.is_visible() && obj.imp().load_button.is_visible() {
                    obj.load();
                }
            });
        }
    }

    impl WidgetImpl for CommentsSection {}
    impl BoxImpl for CommentsSection {}
}
