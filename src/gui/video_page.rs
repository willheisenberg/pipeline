use std::{borrow::Borrow, cell::RefCell, path::Path, rc::Rc};

use adw::Toast;
use clapper::MediaItem;
use clapper_gtk::prelude::AvExt;
use gdk::prelude::SettingsExt;
use glib::{Object, clone, object::Cast, subclass::types::ObjectSubclassIsExt};
use gtk::prelude::WidgetExt;
use url::Url;

use crate::{
    backend::{Client, Video},
    gspawn,
    gui::utility::Utility,
};

use super::window::Window;

gtk::glib::wrapper! {
    pub struct VideoPage(ObjectSubclass<imp::VideoPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::gio::ActionGroup, gtk::gio::ActionMap, gtk::Accessible, gtk::Buildable,
            gtk::ConstraintTarget;
}

impl VideoPage {
    pub fn new(video: &Video, client: &Client) -> Self {
        Object::builder()
            .property("client", client)
            .property("video", video)
            .build()
    }

    pub fn play(&self) {
        self.set_external(false);
        if let Some(video) = self.video() {
            let imp = self.imp();
            // Play with internal clapper
            let player = imp
                .clapper
                .player()
                .expect("Clapper does not have a player");
            let queue = player.queue().expect("Clapper does not have a queue");
            queue.clear();
            queue.add_item(&MediaItem::new(
                &self.convert_to_clapper_playable_url(&video),
            ));
            player.play();
        } else {
            self.pause();
        }
    }

    /// Restart the current video at the same position, e.g. to apply changed playback options.
    fn reload_at_position(&self) {
        let Some(player) = self.imp().clapper.player() else {
            return;
        };
        if self.video().is_none()
            || self.external()
            || player.state() == clapper::PlayerState::Stopped
        {
            return;
        }
        let position = player.position();
        self.play();

        let handler: Rc<RefCell<Option<glib::SignalHandlerId>>> = Default::default();
        let id = player.connect_state_notify(clone!(
            #[strong]
            handler,
            move |p| {
                if p.state() == clapper::PlayerState::Playing {
                    p.seek(position);
                    if let Some(id) = handler.take() {
                        glib::prelude::ObjectExt::disconnect(p, id);
                    }
                }
            }
        ));
        handler.replace(Some(id));
    }

    pub fn play_pause(&self) {
        let player = self
            .imp()
            .clapper
            .player()
            .expect("Clapper does not have a player");
        match player.state() {
            clapper::PlayerState::Paused => player.play(),
            clapper::PlayerState::Playing => player.pause(),
            _ => {}
        }
    }

    fn seek_by(&self, dt: f64) {
        let player = self.imp().clapper.player();
        if let Some(player) = player
            && let Some(duration) = player
                .queue()
                .and_then(|q| q.current_item())
                .map(|i| i.duration())
        {
            let mut pending_position = player.position() + dt;
            if pending_position < 0.0 {
                pending_position = 0.0;
            } else if pending_position > duration {
                pending_position = duration;
            }
            player.seek(pending_position);
        }
    }

    fn seek_to_percent(&self, percent: f64) {
        let player = self.imp().clapper.player();
        if let Some(player) = player
            && let Some(duration) = player
                .queue()
                .and_then(|q| q.current_item())
                .map(|i| i.duration())
        {
            let pending_position = percent * duration;
            player.seek(pending_position);
        }
    }

    pub fn play_external(&self) {
        self.pause();
        self.set_external(true);

        if let Some(video) = self.video() {
            let imp = self.imp();

            let player = imp.settings.string("player");

            if player.is_empty() {
                self.window().show_toast(
                    Toast::builder()
                        .title(gettextrs::gettext(
                            "Configure your external player in the preferences first",
                        ))
                        .build(),
                );
                return;
            }

            let player_is_clapper = player
                .split_whitespace()
                .any(|w| w == "clapper" || w == "com.github.rafostar.Clapper");
            let url = if player_is_clapper {
                self.convert_to_clapper_playable_url(&video)
            } else {
                self.downloaded_path_or_url(&video)
            };
            let remove_gsk_renderer_env_variable = imp.settings.boolean("cairo-software-renderer");

            gspawn!(clone!(
                #[weak(rename_to = s)]
                self,
                async move {
                    let res =
                        Utility::run_command_on_url(player, url, remove_gsk_renderer_env_variable)
                            .await;
                    if let Err(e) = res {
                        s.window()
                            .display_error(gettextrs::gettext("Failed to spawn video player"), e);
                    }
                }
            ));
        }
    }

    pub fn pause(&self) {
        // Stop playing.
        let player = self
            .imp()
            .clapper
            .player()
            .expect("Clapper does not have a player");
        player.pause();
    }

    pub fn finished(&self) -> bool {
        if self.external() {
            return true;
        }

        let player = self
            .imp()
            .clapper
            .player()
            .expect("Clapper does not have a player");

        if let Some(duration) = player
            .queue()
            .and_then(|q| q.current_item())
            .map(|i| i.duration())
        {
            duration == player.position()
        } else {
            true
        }
    }

    fn window(&self) -> Window {
        self.root().unwrap().dynamic_cast().unwrap()
    }

    fn try_get_downloaded(&self, video: &Video) -> Option<String> {
        if let Some(path) = video.downloaded_path() {
            if Path::new(&path).exists() {
                Some(path.clone())
            } else {
                self.client().remove_downloaded(video);
                video.set_downloaded_path(None::<String>);
                self.window().show_toast(
                    Toast::builder()
                        .title(gettextrs::gettext(
                            "Downloaded video not available locally anymore",
                        ))
                        .build(),
                );
                None
            }
        } else {
            None
        }
    }

    fn downloaded_path_or_url(&self, video: &Video) -> String {
        if let Some(downloaded) = self.try_get_downloaded(video) {
            downloaded
        } else {
            video.playable_url().to_string()
        }
    }

    fn convert_to_clapper_playable_url(&self, video: &Video) -> String {
        if let Some(downloaded) = self
            .try_get_downloaded(video)
            .and_then(|d| Url::from_file_path(d).ok())
        {
            return downloaded.to_string();
        }

        let url = video.playable_url().to_string();
        match video.id().platform.borrow() {
            "peertube" => {
                // This would be better expressed as `Url::set_scheme`, but this would error as `http(s)` is "special" and `peertube` is not.
                if let Some((_, rest)) = url.split_once("://") {
                    format!("peertube://{rest}")
                } else {
                    url
                }
            }
            _ => url,
        }
    }
}

pub mod imp {
    use std::cell::Cell;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::marker::PhantomData;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;

    use adw::subclass::bin::BinImpl;
    use clapper_gtk::prelude::AvExt;
    use gdk::gio::SimpleAction;
    use gdk::gio::SimpleActionGroup;
    use glib::Propagation;
    use glib::Properties;
    use glib::clone;
    use glib::subclass::InitializingObject;
    use glib::subclass::Signal;
    use gtk::CallbackAction;
    use gtk::CompositeTemplate;
    use gtk::Shortcut;
    use gtk::ShortcutController;
    use gtk::ShortcutTrigger;
    use gtk::gio;
    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;

    use crate::backend::Channel;
    use crate::backend::Client;
    use crate::backend::Video;
    use crate::config::APP_ID;
    use crate::config::BASE_ID;
    use crate::gspawn;
    use crate::gui::utility::Utility;

    static INSTANCE_COUNT: AtomicUsize = AtomicUsize::new(0);

    #[derive(CompositeTemplate, Properties)]
    #[template(resource = "/ui/video_page.ui")]
    #[properties(wrapper_type = super::VideoPage)]
    pub struct VideoPage {
        #[template_child]
        pub(super) clapper: TemplateChild<clapper_gtk::Video>,
        #[property(get, set = Self::set_video, nullable)]
        video: RefCell<Option<Video>>,
        #[property(get = Self::get_state, builder(clapper::PlayerState::Stopped))]
        state: PhantomData<clapper::PlayerState>,
        #[property(get = Self::get_duration)]
        duration: PhantomData<f64>,
        #[property(get = Self::get_position)]
        position: PhantomData<f64>,

        #[template_child]
        billboard: TemplateChild<clapper_gtk::Billboard>,
        #[template_child]
        paned: TemplateChild<gtk::Paned>,
        #[template_child]
        comments_toggle: TemplateChild<gtk::ToggleButton>,

        #[property(get, set)]
        fullscreened: Cell<bool>,
        #[property(get, set)]
        show_sidebar_visible: Cell<bool>,
        #[property(get, set)]
        primary_menu_visible: Cell<bool>,

        #[property(get, set)]
        external: Cell<bool>,
        #[property(get, set)]
        show_comments: Cell<bool>,

        #[property(get, set)]
        client: RefCell<Client>,

        watch: RefCell<Option<gtk::ExpressionWatch>>,
        pub settings: gtk::gio::Settings,
    }

    impl Default for VideoPage {
        fn default() -> Self {
            Self {
                clapper: Default::default(),
                video: Default::default(),
                billboard: Default::default(),
                paned: Default::default(),
                comments_toggle: Default::default(),
                fullscreened: Default::default(),
                state: Default::default(),
                position: Default::default(),
                duration: Default::default(),
                show_sidebar_visible: Default::default(),
                primary_menu_visible: Default::default(),
                external: Default::default(),
                show_comments: Default::default(),
                client: Default::default(),
                watch: Default::default(),
                settings: gtk::gio::Settings::new(BASE_ID),
            }
        }
    }

    impl VideoPage {
        // Recommended syntax is ugly and the item will be moved to `pedantic` soon.
        #[allow(clippy::assigning_clones)]
        fn set_video(&self, video: Option<Video>) {
            *self.video.borrow_mut() = video.clone();
            // Every video starts with its description.
            self.comments_toggle.set_active(false);

            if let Some(video) = video {
                let obj = self.obj();
                let client = obj.client();

                // Load additional data
                gspawn!(
                    clone!(
                        #[weak]
                        obj,
                        #[weak]
                        client,
                        #[weak]
                        video,
                        async move {
                            let result = client.populate_video_information(&video.id()).await;
                            if let Err(e) = result {
                                log::error!("Failed to populate video information: {e}");
                                obj.window().display_error(
                                    gettextrs::gettext("Failed to populate video information"),
                                    Box::new(e),
                                );
                            }

                            // The video thumbnail could have changed after updating the information; reload the thumbnail.
                            client.populate_thumbnail(&video).await;

                            let result = client
                                .populate_channel_information(&video.uploader().id())
                                .await;
                            if let Err(e) = result {
                                log::error!("Failed to populate channel information: {e}");
                                obj.window().display_error(
                                    gettextrs::gettext("Failed to fetch channel information"),
                                    Box::new(e),
                                );
                            }
                        },
                    ),
                    glib::Priority::LOW
                );
            }
        }

        fn get_state(&self) -> clapper::PlayerState {
            self.clapper
                .player()
                .expect("Clapper to have a player")
                .state()
        }

        fn get_position(&self) -> f64 {
            self.clapper
                .player()
                .expect("Clapper to have a player")
                .position()
        }

        fn get_duration(&self) -> f64 {
            self.clapper
                .player()
                .expect("Clapper to have a player")
                .queue()
                .expect("Player to have a queue")
                .current_item()
                .expect("Queue to have a current item")
                .duration()
        }
    }

    #[gtk::template_callbacks]
    impl VideoPage {
        #[template_callback(function)]
        fn format_uploaded(uploaded: String) -> String {
            gettextrs::gettext("Uploaded {}").replace("{}", &uploaded)
        }

        #[template_callback]
        fn display_channel(&self) {
            let obj = self.obj();
            if let Some(channel) = obj.video().map(|v| v.uploader()) {
                obj.emit_by_name::<()>("display-channel", &[&channel]);
            }
        }

        /// Add the video quality choices to the "Video" submenu of the player's extra menu.
        ///
        /// Clapper has no API for that, but its menu is a plain `GMenu` that can be extended.
        fn add_quality_to_player_menu(&self) {
            fn find_extra_menu(widget: &gtk::Widget) -> Option<clapper_gtk::ExtraMenuButton> {
                if let Some(button) = widget.downcast_ref::<clapper_gtk::ExtraMenuButton>() {
                    return Some(button.clone());
                }
                let mut child = widget.first_child();
                while let Some(c) = child {
                    if let Some(found) = find_extra_menu(&c) {
                        return Some(found);
                    }
                    child = c.next_sibling();
                }
                None
            }

            let video_menu = find_extra_menu(self.clapper.upcast_ref())
                .and_then(|b| b.first_child())
                .and_then(|c| c.downcast::<gtk::MenuButton>().ok())
                .and_then(|b| b.popover())
                .and_then(|p| p.downcast::<gtk::PopoverMenu>().ok())
                .and_then(|p| p.menu_model())
                .and_then(|m| m.item_link(0, gio::MENU_LINK_SECTION))
                .and_then(|section| {
                    (0..section.n_items())
                        .find_map(|i| section.item_link(i, gio::MENU_LINK_SUBMENU))
                })
                .and_then(|m| m.downcast::<gio::Menu>().ok());
            let Some(video_menu) = video_menu else {
                log::warn!("Could not find the video menu of the player");
                return;
            };

            let quality_menu = gio::Menu::new();
            for (label, value) in [
                (gettextrs::gettext("Automatic"), "auto"),
                ("2160p".to_owned(), "2160"),
                ("1440p".to_owned(), "1440"),
                ("1080p".to_owned(), "1080"),
                ("720p".to_owned(), "720"),
                ("480p".to_owned(), "480"),
                ("360p".to_owned(), "360"),
            ] {
                let item = gio::MenuItem::new(Some(&label), None);
                item.set_action_and_target_value(
                    Some("quality.player-video-quality"),
                    Some(&value.to_variant()),
                );
                quality_menu.append_item(&item);
            }
            video_menu.insert_section(0, Some(&gettextrs::gettext("Quality")), &quality_menu);
        }

        #[template_callback]
        fn toggle_fullscreen(&self) {
            let obj = self.obj();
            obj.set_fullscreened(!obj.fullscreened());
        }

        #[template_callback]
        fn download(&self) {
            let obj = self.obj();
            if let Some(video) = obj.video() {
                obj.emit_by_name::<()>("download-video", &[&video]);
            }
        }

        #[template_callback]
        fn remove_downloaded(&self) {
            let obj = self.obj();
            if let Some(video) = obj.video() {
                obj.emit_by_name::<()>("remove-downloaded", &[&video]);
            }
        }

        #[template_callback]
        fn play_external(&self) {
            let obj = self.obj();
            obj.play_external();
        }

        #[template_callback]
        fn copy_to_clipboard(&self) {
            let obj = self.obj();
            if let Some(video) = obj.video() {
                obj.emit_by_name::<()>("copy-video-url-to-clipboard", &[&video]);
            }
        }

        fn setup_actions(&self) {
            let obj = self.obj();

            let action_play_pause = SimpleAction::new("play-pause", None);
            action_play_pause.connect_activate(clone!(
                #[weak]
                obj,
                move |_, _| {
                    obj.play_pause();
                }
            ));
            let action_seek_forward = SimpleAction::new("seek-forward", None);
            action_seek_forward.connect_activate(clone!(
                #[weak]
                obj,
                move |_, _| {
                    // TODO: Maybe configurable duration.
                    obj.seek_by(10.0);
                    obj.imp()
                        .billboard
                        .post_message("media-seek-forward", &gettextrs::gettext("10 Seconds"));
                }
            ));

            let action_seek_backward = SimpleAction::new("seek-backward", None);
            action_seek_backward.connect_activate(clone!(
                #[weak]
                obj,
                move |_, _| {
                    // TODO: Maybe configurable duration.
                    obj.seek_by(-10.0);
                    obj.imp()
                        .billboard
                        .post_message("media-seek-backward", &gettextrs::gettext("10 Seconds"));
                }
            ));

            let action_seek_percentile =
                SimpleAction::new("seek-percentile", Some(&i32::static_variant_type()));
            action_seek_percentile.connect_activate(clone!(
                #[weak]
                obj,
                move |_, parameter| {
                    let parameter: i32 = parameter.unwrap().get().unwrap();
                    obj.seek_to_percent((parameter as f64) / 10.0)
                }
            ));

            self.clapper.connect_seek_request(clone!(
                #[weak]
                obj,
                move |_, forward| {
                    // TODO: Maybe configurable duration.
                    if forward {
                        obj.seek_by(10.);
                        obj.imp()
                            .billboard
                            .post_message("media-seek-forward", &gettextrs::gettext("10 Seconds"));
                    } else {
                        obj.seek_by(-10.);
                        obj.imp()
                            .billboard
                            .post_message("media-seek-backward", &gettextrs::gettext("10 Seconds"));
                    }
                }
            ));

            let actions = SimpleActionGroup::new();
            obj.insert_action_group("video", Some(&actions));
            actions.add_action(&action_play_pause);
            actions.add_action(&action_seek_forward);
            actions.add_action(&action_seek_backward);
            actions.add_action(&action_seek_percentile);

            let clapper_actions = [
                "speed-up",
                "speed-down",
                "volume-up",
                "volume-down",
                "toggle-mute",
            ];
            let clapper = self.clapper.get();
            for action_name in clapper_actions {
                let action = SimpleAction::new(action_name, None);
                action.connect_activate(clone!(
                    #[weak]
                    clapper,
                    move |_, _| {
                        let _ = clapper.activate_action(&format!("video.{action_name}"), None);
                    }
                ));
                actions.add_action(&action);
            }
        }

        fn setup(&self) {
            let obj = self.obj();
            let settings = &self.settings;
            let billboard = &self.billboard;

            let shortcut_escape = Shortcut::new(
                Some(
                    ShortcutTrigger::parse_string("Escape")
                        .expect("Escape to be a valid shortcut trigger"),
                ),
                Some(CallbackAction::new(clone!(
                    #[weak]
                    obj,
                    #[upgrade_or_panic]
                    move |_, _| {
                        if obj.fullscreened() {
                            obj.set_fullscreened(false);
                            Propagation::Stop
                        } else {
                            Propagation::Proceed
                        }
                    }
                ))),
            );
            let shortcut_fullscreen = Shortcut::new(
                Some(
                    ShortcutTrigger::parse_string("F|F11")
                        .expect("F|F11 to be a valid shortcut trigger"),
                ),
                Some(CallbackAction::new(clone!(
                    #[weak]
                    obj,
                    #[upgrade_or_panic]
                    move |_, _| {
                        obj.imp().toggle_fullscreen();
                        Propagation::Stop
                    }
                ))),
            );

            let shortcut_controller = ShortcutController::new();
            shortcut_controller.add_shortcut(shortcut_escape);
            shortcut_controller.add_shortcut(shortcut_fullscreen);
            obj.add_controller(shortcut_controller);

            // Set up MPRIS
            // Make sure that every instance of VideoPage gets its own own_name, otherwise having multiple videos opened at the same time (e.g. one in the bottom bar and one in the navigation stack) would overwrite each other.
            let player = self.clapper.player().expect("Clapper to have a Player");
            let proxies = player.enhancer_proxies();
            let mpris = proxies
                .as_ref()
                .and_then(|p| p.proxy_by_module("clapper-mpris"));

            if let Some(mpris) = mpris {
                mpris.set_locally(HashMap::from([
                    ("app-id", &APP_ID.to_value()),
                    (
                        "own-name",
                        &format!(
                            "org.mpris.MediaPlayer2.tubefeeder.instance{}",
                            INSTANCE_COUNT.fetch_add(1, Ordering::Relaxed)
                        )
                        .to_value(),
                    ),
                    ("identity", &gettextrs::gettext("Pipeline").to_value()),
                    ("desktop-entry", &APP_ID.to_value()),
                ]));
                mpris.set_target_creation_allowed(true);
            }

            // Playback options, only understood by the yt-dlp enhancer patched for Pipeline.
            let ytdlp = proxies
                .as_ref()
                .and_then(|p| p.proxy_by_module("clapper_yt_dlp"))
                .filter(|p| p.version().is_some_and(|v| v.contains("pipeline")));
            if let Some(ytdlp) = ytdlp {
                let apply = clone!(
                    #[weak]
                    settings,
                    #[weak]
                    ytdlp,
                    move || {
                        ytdlp.set_locally(HashMap::from([
                            (
                                "video-height",
                                &settings
                                    .string("player-video-quality")
                                    .parse::<i32>()
                                    .unwrap_or(0)
                                    .to_value(),
                            ),
                            (
                                "prefer-hls",
                                &settings.boolean("player-prefer-hls").to_value(),
                            ),
                        ]));
                    }
                );
                apply();
                for key in ["player-video-quality", "player-prefer-hls"] {
                    settings.connect_changed(
                        Some(key),
                        clone!(
                            #[weak]
                            obj,
                            #[strong]
                            apply,
                            move |_, _| {
                                apply();
                                obj.reload_at_position();
                            }
                        ),
                    );
                }
                let quality_actions = SimpleActionGroup::new();
                quality_actions.add_action(&settings.create_action("player-video-quality"));
                obj.insert_action_group("quality", Some(&quality_actions));
                self.add_quality_to_player_menu();
            }

            player.connect_state_notify(clone!(
                #[weak]
                settings,
                move |p| {
                    let _ =
                        settings.set_uint("player-adaptive-start-bitrate", p.adaptive_bandwidth());
                }
            ));

            // Remember the size of the player chosen by dragging the divider.
            // A negative value means "never dragged", leaving the size to GTK.
            // Not a plain binding, as GtkPaned rejects negative positions.
            let paned = self.paned.get();
            let position = settings.int("video-pane-position");
            if position >= 0 {
                paned.set_position(position);
            }
            paned.connect_position_notify(clone!(
                #[weak]
                settings,
                move |p| {
                    if p.is_position_set() {
                        let _ = settings.set_int("video-pane-position", p.position());
                    }
                }
            ));
            settings
                .bind("show-comments", &*obj, "show-comments")
                .get()
                .build();
            obj.connect_show_comments_notify(clone!(
                #[weak(rename_to = imp)]
                self,
                move |o| {
                    if !o.show_comments() {
                        imp.comments_toggle.set_active(false);
                    }
                }
            ));

            // Set up player settings
            settings.bind("player-volume", &player, "volume").build();
            settings.bind("player-speed", &player, "speed").build();
            settings
                .bind("player-subtitles-enabled", &player, "subtitles-enabled")
                .build();

            // Display billboard upon volume or speed change
            player.connect_volume_notify(clone!(
                #[weak]
                billboard,
                move |_| {
                    billboard.announce_volume();
                }
            ));

            player.connect_speed_notify(clone!(
                #[weak]
                billboard,
                move |_| {
                    billboard.announce_speed();
                }
            ));

            player.connect_state_notify(clone!(
                #[weak]
                obj,
                move |_player| {
                    obj.notify_state();
                }
            ));

            player.connect_position_notify(clone!(
                #[weak]
                obj,
                move |_player| {
                    obj.notify_position();
                }
            ));

            let watch = player
                .property_expression("queue")
                .chain_property::<clapper::Queue>("current-item")
                .chain_property::<clapper::MediaItem>("duration")
                .watch(
                    Some(&player),
                    clone!(
                        #[weak]
                        obj,
                        move || {
                            obj.notify_duration();
                        }
                    ),
                );

            self.watch.replace(Some(watch));

            // Set initial bit rate from last observed bit rate.
            // Very crude approximation, but is simple to implement.
            // A more involved implementation could look at the history of bitrates.
            settings
                .bind(
                    "player-adaptive-start-bitrate",
                    &player,
                    "adaptive-start-bitrate",
                )
                .build();
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for VideoPage {
        const NAME: &'static str = "TFVideoPage";
        type Type = super::VideoPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            clapper_gtk::Video::ensure_type();
            clapper_gtk::Billboard::ensure_type();
            Self::bind_template(klass);
            Self::bind_template_callbacks(klass);
            Utility::bind_template_callbacks(klass);
        }

        fn instance_init(obj: &InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for VideoPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.setup();
            self.setup_actions();
        }

        fn signals() -> &'static [Signal] {
            static SIGNALS: std::sync::LazyLock<Vec<Signal>> = std::sync::LazyLock::new(|| {
                vec![
                    Signal::builder("display-channel")
                        .param_types([Channel::static_type()])
                        .build(),
                    Signal::builder("download-video")
                        .param_types([Video::static_type()])
                        .build(),
                    Signal::builder("remove-downloaded")
                        .param_types([Video::static_type()])
                        .build(),
                    Signal::builder("copy-video-url-to-clipboard")
                        .param_types([Video::static_type()])
                        .build(),
                ]
            });
            SIGNALS.as_ref()
        }

        fn dispose(&self) {
            if let Some(watch) = self.watch.borrow().as_ref() {
                watch.unwatch();
            }
        }
    }

    impl WidgetImpl for VideoPage {
        fn grab_focus(&self) -> bool {
            self.clapper.grab_focus()
        }
    }
    impl BinImpl for VideoPage {}
}
