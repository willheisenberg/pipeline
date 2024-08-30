use std::{
    borrow::Borrow,
    process::{Command, Stdio},
};

use clapper::MediaItem;
use gdk::prelude::SettingsExt;
use glib::{clone, object::Cast, subclass::types::ObjectSubclassIsExt};
use gtk::prelude::WidgetExt;

use crate::{backend::Video, gspawn, tspawn};

use super::window::Window;

gtk::glib::wrapper! {
    pub struct VideoPage(ObjectSubclass<imp::VideoPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::gio::ActionGroup, gtk::gio::ActionMap, gtk::Accessible, gtk::Buildable,
            gtk::ConstraintTarget;
}

impl VideoPage {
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
            queue.add_item(&MediaItem::new(&Self::convert_to_clapper_playable_url(
                &video,
            )));
            player.play();
        } else {
            self.pause();
        }
    }

    fn play_pause(&self) {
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

    pub fn play_external(&self) {
        self.pause();
        self.set_external(true);

        if let Some(video) = self.video() {
            let url = video.playable_url();
            let imp = self.imp();

            let mut player = imp.settings.string("player").to_string();

            if crate::config::FLATPAK {
                player = format!("flatpak-spawn --host {}", player);
            }

            gspawn!(clone!(
                #[strong(rename_to = s)]
                self,
                #[strong]
                url,
                #[strong]
                player,
                async move {
                    let error = tspawn!(async move {
                        let mut player_iter = player.split(' ');
                        let program = player_iter.next().expect("Non-empty player to be defined");
                        let args: Vec<_> = player_iter.collect();

                        let stdout = if log::log_enabled!(log::Level::Debug) {
                            Stdio::inherit()
                        } else {
                            Stdio::null()
                        };

                        let stderr = if log::log_enabled!(log::Level::Error) {
                            Stdio::inherit()
                        } else {
                            Stdio::null()
                        };

                        let child = Command::new(program)
                            .args(args)
                            .arg(url.to_string())
                            .stdout(stdout)
                            .stderr(stderr)
                            .stdin(Stdio::null())
                            .spawn();

                        match child {
                            Ok(mut child) => {
                                log::debug!("Successfully spawned child program");
                                match child.wait() {
                                    Ok(s) => {
                                        if !s.success() {
                                            Some(Box::<dyn std::error::Error + Sync + Send>::from(format!("The external player did not terminate successfully, code: {}", s.code().unwrap_or(-1))))
                                        } else {
                                            None
                                        }
                                    },
                                    Err(e) => Some(Box::new(e) as Box<dyn std::error::Error + Sync + Send>)
                                }
                            }
                            Err(e) => {
                                log::error!("Failed to spawn child program");
                                Some(Box::new(e) as Box<dyn std::error::Error + Sync + Send>)
                            }
                        }
                    })
                    .await
                    .expect("Failed to spawn tokio");

                    if let Some(error) = error {
                        s.window().display_error(
                            gettextrs::gettext("Failed to spawn video player"),
                            error,
                        );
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

    fn window(&self) -> Window {
        self.root().unwrap().dynamic_cast().unwrap()
    }

    fn convert_to_clapper_playable_url(video: &Video) -> String {
        let url = video.playable_url().to_string();
        match video.id().platform.borrow() {
            "peertube" => {
                // This would be better expressed as `Url::set_scheme`, but this would error as `http(s)` is "special" and `peertube` is not.
                if let Some((_, rest)) = url.split_once("://") {
                    format!("peertube://{}", rest)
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

    use adw::subclass::bin::BinImpl;
    use clapper::Mpris;
    use glib::clone;
    use glib::subclass::InitializingObject;
    use glib::subclass::Signal;
    use glib::Propagation;
    use glib::Properties;
    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;
    use gtk::CallbackAction;
    use gtk::CompositeTemplate;
    use gtk::Shortcut;
    use gtk::ShortcutController;
    use gtk::ShortcutTrigger;
    use once_cell::sync::Lazy;

    use crate::backend::Channel;
    use crate::backend::Client;
    use crate::backend::Video;
    use crate::config::APP_ID;
    use crate::gspawn;
    use crate::gui::utility::Utility;

    #[derive(CompositeTemplate, Properties)]
    #[template(resource = "/ui/video_page.ui")]
    #[properties(wrapper_type = super::VideoPage)]
    pub struct VideoPage {
        #[template_child]
        pub(super) clapper: TemplateChild<clapper_gtk::Video>,
        #[property(get, set = Self::set_video, nullable)]
        video: RefCell<Option<Video>>,

        #[property(get, set)]
        fullscreened: Cell<bool>,

        #[property(get, set)]
        external: Cell<bool>,

        #[property(get, set)]
        client: RefCell<Client>,

        pub settings: gtk::gio::Settings,
    }

    impl Default for VideoPage {
        fn default() -> Self {
            Self {
                clapper: Default::default(),
                video: Default::default(),
                fullscreened: Default::default(),
                external: Default::default(),
                client: Default::default(),
                settings: gtk::gio::Settings::new(APP_ID),
            }
        }
    }

    impl VideoPage {
        // Recommended syntax is ugly and the item will be moved to `pedantic` soon.
        #[allow(clippy::assigning_clones)]
        fn set_video(&self, video: Option<Video>) {
            *self.video.borrow_mut() = video.clone();

            if let Some(video) = video {
                let obj = self.obj();
                let client = obj.client();

                // Load additional data
                gspawn!(clone!(
                    #[strong]
                    obj,
                    #[strong]
                    client,
                    #[strong]
                    video,
                    async move {
                        let result = client.populate_video_information(&video.id()).await;
                        if let Err(e) = result {
                            log::error!("Failed to populate video information: {}", e);
                            obj.window().display_error(
                                gettextrs::gettext("Failed to populate video information"),
                                Box::new(e),
                            );
                        }

                        let result = client
                            .populate_channel_information(&video.uploader().id())
                            .await;
                        if let Err(e) = result {
                            log::error!("Failed to populate channel information: {}", e);
                            obj.window().display_error(
                                gettextrs::gettext("Failed to channel information"),
                                Box::new(e),
                            );
                        }
                    }
                ));
            }
        }
    }

    #[gtk::template_callbacks]
    impl VideoPage {
        #[template_callback(function)]
        fn format_subscribers(subscribers: u64) -> String {
            gettextrs::ngettext(
                "one subscriber",
                "{} subscribers",
                subscribers.try_into().unwrap_or_default(),
            )
            .replace("{}", &Utility::format_number_compact(subscribers))
        }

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

        #[template_callback]
        fn toggle_fullscreen(&self) {
            let obj = self.obj();
            obj.set_fullscreened(!obj.fullscreened());
        }

        fn setup(&self) {
            let obj = self.obj();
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
                            obj.pause();
                            Propagation::Proceed
                        }
                    }
                ))),
            );

            let shortcut_controller = ShortcutController::new();
            shortcut_controller.add_shortcut(shortcut_escape);
            obj.add_controller(shortcut_controller);

            // Set up MPRIS
            let player = self.clapper.player().expect("Clapper to have a Player");
            let mpris = Mpris::new(
                "org.mpris.MediaPlayer2.tubefeeder",
                &gettextrs::gettext("Pipeline"),
                Some("de.schmidhuberj.tubefeeder"),
            );

            player.add_feature(&mpris);

            // Set up player settings
            let settings = &self.settings;
            settings.bind("player-volume", &player, "volume").build();
            settings.bind("player-speed", &player, "speed").build();
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for VideoPage {
        const NAME: &'static str = "TFVideoPage";
        type Type = super::VideoPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            clapper_gtk::Video::ensure_type();
            Self::bind_template(klass);
            Self::bind_template_callbacks(klass);
            Utility::bind_template_callbacks(klass);

            klass.add_shortcut(&Shortcut::new(
                Some(ShortcutTrigger::parse_string("space").expect("Space to be a valid shortcut")),
                Some(CallbackAction::new(|obj, _| {
                    let obj: &super::VideoPage =
                        obj.dynamic_cast_ref().expect("Widget to be a VideoPage");
                    obj.play_pause();
                    Propagation::Stop
                })),
            ))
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
        }

        fn signals() -> &'static [Signal] {
            static SIGNALS: Lazy<Vec<Signal>> = Lazy::new(|| {
                vec![Signal::builder("display-channel")
                    .param_types([Channel::static_type()])
                    .build()]
            });
            SIGNALS.as_ref()
        }
    }

    impl WidgetImpl for VideoPage {
        fn grab_focus(&self) -> bool {
            self.clapper.grab_focus()
        }
    }
    impl BinImpl for VideoPage {}
}
