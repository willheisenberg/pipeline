gtk::glib::wrapper! {
    pub struct SubscriptionsList(ObjectSubclass<imp::SubscriptionsList>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::gio::ActionGroup, gtk::gio::ActionMap, gtk::Accessible, gtk::Buildable,
            gtk::ConstraintTarget;
}

pub mod imp {
    use adw::subclass::bin::BinImpl;
    use glib::clone;
    use glib::closure_local;
    use glib::subclass::InitializingObject;
    use glib::subclass::Signal;
    use glib::Properties;
    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;
    use gtk::ListBox;
    use gtk::Widget;
    use std::cell::Cell;
    use std::cell::RefCell;
    use std::sync::LazyLock;

    use gtk::CompositeTemplate;

    use crate::backend::Channel;
    use crate::backend::Client;
    use crate::backend::SubscriptionsStore;
    use crate::gui::subscription_item::SubscriptionItem;

    #[derive(CompositeTemplate, Properties, Default)]
    #[template(resource = "/ui/subscriptions_list.ui")]
    #[properties(wrapper_type = super::SubscriptionsList)]
    pub struct SubscriptionsList {
        #[template_child]
        list: TemplateChild<ListBox>,

        #[property(get, set = Self::set_model)]
        model: RefCell<Option<SubscriptionsStore>>,
        #[property(get, set, nullable)]
        selected: RefCell<Option<Channel>>,
        #[property(get, set)]
        compact: Cell<bool>,

        #[property(get, set)]
        client: RefCell<Client>,
    }

    impl SubscriptionsList {
        fn set_model(&self, model: SubscriptionsStore) {
            let obj = self.obj();
            obj.property_expression("selected")
                .bind(&model, "selected", Widget::NONE);

            self.list.bind_model(
                Some(&model),
                clone!(
                    #[strong]
                    obj,
                    move |channel| {
                        let channel = channel
                            .dynamic_cast_ref::<Channel>()
                            .expect("SubscriptionsStore to only contain channels");
                        let subscription_item = SubscriptionItem::new();
                        subscription_item.set_channel(channel);
                        subscription_item.connect_closure(
                            "show-unsubscribe-toast",
                            false,
                            closure_local!(
                                #[weak]
                                obj,
                                move |_: SubscriptionItem, channel: Channel| {
                                    obj.emit_by_name::<()>("show-unsubscribe-toast", &[&channel]);
                                }
                            ),
                        );
                        obj.property_expression("client").bind(
                            &subscription_item,
                            "client",
                            Widget::NONE,
                        );
                        obj.property_expression("compact").bind(
                            &subscription_item,
                            "compact",
                            Widget::NONE,
                        );
                        subscription_item.into()
                    }
                ),
            );
        }

        pub(super) fn setup(&self) {
            let obj = self.obj();

            self.list.connect_row_activated(clone!(
                #[strong]
                obj,
                move |_list_view, row| {
                    let subscription_item = row
                        .dynamic_cast_ref::<SubscriptionItem>()
                        .expect("Row of subscription list to be a subscription item");
                    let channel = subscription_item.channel();
                    obj.emit_by_name::<()>("display-channel", &[&channel]);
                }
            ));
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SubscriptionsList {
        const NAME: &'static str = "TFSubscriptionsList";
        type Type = super::SubscriptionsList;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            Self::bind_template(klass);
        }

        fn instance_init(obj: &InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for SubscriptionsList {
        fn constructed(&self) {
            self.parent_constructed();
            self.setup();
        }

        fn signals() -> &'static [Signal] {
            static SIGNALS: LazyLock<Vec<Signal>> = LazyLock::new(|| {
                vec![
                    Signal::builder("display-channel")
                        .param_types([Channel::static_type()])
                        .build(),
                    Signal::builder("show-unsubscribe-toast")
                        .param_types([Channel::static_type()])
                        .build(),
                ]
            });
            SIGNALS.as_ref()
        }
    }

    impl WidgetImpl for SubscriptionsList {}
    impl BinImpl for SubscriptionsList {}
}
