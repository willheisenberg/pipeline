use gtk::glib::Object;

gtk::glib::wrapper! {
    pub struct ChannelItem(ObjectSubclass<imp::ChannelItem>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::gio::ActionGroup, gtk::gio::ActionMap, gtk::Accessible, gtk::Buildable,
            gtk::ConstraintTarget;
}

impl Default for ChannelItem {
    fn default() -> Self {
        Self::new()
    }
}

impl ChannelItem {
    pub fn new() -> Self {
        let s: Self = Object::builder::<Self>().build();
        s
    }
}

pub mod imp {
    use std::cell::RefCell;

    use gdk::gio;
    use gdk::gio::SimpleAction;
    use gdk::gio::SimpleActionGroup;
    use glib::clone;
    use glib::subclass::InitializingObject;
    use glib::Properties;
    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;
    use gtk::CompositeTemplate;
    use gtk::PopoverMenu;

    use crate::backend::Channel;
    use crate::backend::Client;
    use crate::gui::utility::Utility;

    #[derive(CompositeTemplate, Default, Properties)]
    #[template(resource = "/ui/channel_item.ui")]
    #[properties(wrapper_type = super::ChannelItem)]
    pub struct ChannelItem {
        #[template_child]
        popover_menu: TemplateChild<PopoverMenu>,

        #[property(get, set)]
        channel: RefCell<Option<Channel>>,

        #[property(get, set)]
        client: RefCell<Client>,
    }

    #[gtk::template_callbacks]
    impl ChannelItem {
        #[template_callback]
        pub fn handle_right_clicked(&self) {
            self.popover_menu.set_menu_model(Some(&self.create_menu()));
            self.popover_menu.popup();
        }

        #[template_callback(function)]
        fn format_subscribers(subscribers: u64) -> String {
            gettextrs::ngettext(
                "One Subscriber",
                "{} Subscribers",
                subscribers.try_into().unwrap_or_default(),
            )
            .replace("{}", &Utility::format_number_compact(subscribers))
        }

        #[template_callback(function)]
        fn format_platform(platform: &str) -> &str {
            match platform {
                "youtube" => "YouTube",
                "peertube" => "Peertube",
                _ => "",
            }
        }

        fn setup_actions(&self) {
            let obj = self.obj();
            let action_subscribe = SimpleAction::new("subscribe", None);
            action_subscribe.connect_activate(clone!(
                #[strong]
                obj,
                move |_, _| {
                    if let Some(channel) = obj.channel() {
                        obj.client().toggle_subscription(channel);
                    }
                }
            ));

            let actions = SimpleActionGroup::new();
            obj.insert_action_group("channel-item", Some(&actions));
            actions.add_action(&action_subscribe);
        }

        fn create_menu(&self) -> gio::Menu {
            let menu = gio::Menu::new();
            if self.obj().channel().is_some_and(|v| v.subscribed()) {
                menu.append(
                    Some(&gettextrs::gettext("Unsubscribe")),
                    Some("channel-item.subscribe"),
                );
            } else {
                menu.append(
                    Some(&gettextrs::gettext("Subscribe")),
                    Some("channel-item.subscribe"),
                );
            }

            menu
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ChannelItem {
        const NAME: &'static str = "TFChannelItem";
        type Type = super::ChannelItem;
        type ParentType = gtk::Box;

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
    impl ObjectImpl for ChannelItem {
        fn constructed(&self) {
            self.parent_constructed();
            self.setup_actions();
        }
    }

    impl WidgetImpl for ChannelItem {}
    impl BoxImpl for ChannelItem {}
}
