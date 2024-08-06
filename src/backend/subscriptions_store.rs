use gdk::gio;
use gdk::prelude::{Cast, ListModelExt};
use gdk::subclass::prelude::ObjectSubclassIsExt;
use glib::Object;

use super::Channel;

// TODO: Section model?
gtk::glib::wrapper! {
    pub struct SubscriptionsStore(ObjectSubclass<imp::SubscriptionsStore>)
        @implements gio::ListModel, gtk::SelectionModel;
}

impl Default for SubscriptionsStore {
    fn default() -> Self {
        Object::builder().build()
    }
}

impl SubscriptionsStore {
    /// Toggle a channel in the list.
    ///
    /// Returns `true` if the channel was added to the list, and `false` if it was removed.
    pub fn toggle(&self, channel: Channel) -> bool {
        let mut channels = self.imp().channels.borrow_mut();

        let index = channels.binary_search_by(|v| v.id().id.cmp(&channel.id().id));
        match index {
            Ok(index) => {
                channels.remove(index);
                drop(channels);
                self.items_changed(index as u32, 1, 0);
                false
            }
            Err(index) => {
                channels.insert(index, channel);
                drop(channels);
                self.items_changed(index as u32, 0, 1);
                self.notify_is_empty();
                true
            }
        }
    }

    pub fn channels(&self) -> Vec<Channel> {
        self.imp().channels.borrow().clone()
    }

    fn items_changed(&self, position: u32, removed: u32, added: u32) {
        self.upcast_ref::<gio::ListModel>()
            .items_changed(position, removed, added);
    }
}

mod imp {
    use gdk::gio;
    use gdk::prelude::Cast;
    use glib::subclass::types::ObjectSubclassExt;
    use glib::types::StaticType;
    use gtk::glib;
    use gtk::prelude::SelectionModelExt;
    use gtk::subclass::selection_model::SelectionModelImpl;
    use std::cell::RefCell;

    use gdk::subclass::prelude::{DerivedObjectProperties, ListModelImpl};
    use gdk::{
        glib::Properties,
        prelude::ObjectExt,
        subclass::prelude::{ObjectImpl, ObjectSubclass},
    };

    use crate::backend::Channel;

    #[derive(Default, Properties)]
    #[properties(wrapper_type = super::SubscriptionsStore)]
    pub struct SubscriptionsStore {
        #[property(name = "is-empty", type = bool, get = |s: &Self| s.channels.borrow().is_empty())]
        pub(super) channels: RefCell<Vec<Channel>>,

        #[property(get, set = Self::set_selected, nullable)]
        selected: RefCell<Option<Channel>>,
    }

    impl SubscriptionsStore {
        fn set_selected(&self, selected: Option<Channel>) {
            self.selected.replace(selected);
            // Don't know where exactly it changed; emit that it changed everywhere.
            let num_videos = self.channels.borrow().len() as u32;
            if num_videos > 0 {
                self.obj().selection_changed(0, num_videos);
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SubscriptionsStore {
        const NAME: &'static str = "TFSubscriptionsStore";
        type Type = super::SubscriptionsStore;
        type Interfaces = (gio::ListModel, gtk::SelectionModel);
    }

    #[glib::derived_properties]
    impl ObjectImpl for SubscriptionsStore {}

    impl ListModelImpl for SubscriptionsStore {
        fn item_type(&self) -> glib::Type {
            Channel::static_type()
        }

        fn n_items(&self) -> u32 {
            self.channels.borrow().len().try_into().unwrap_or_default()
        }

        fn item(&self, position: u32) -> Option<glib::Object> {
            let list = self.channels.borrow();

            list.get(position as usize)
                .map(|o| o.clone().upcast::<glib::Object>())
        }
    }

    impl SelectionModelImpl for SubscriptionsStore {
        fn is_selected(&self, position: u32) -> bool {
            let list = self.channels.borrow();
            let selection = self.selected.borrow();
            let Some(selection) = selection.as_ref() else {
                return false;
            };
            list.get(position as usize)
                .is_some_and(|v| v.id() == selection.id())
        }

        fn selection_in_range(&self, position: u32, n_items: u32) -> gtk::Bitset {
            let result = gtk::Bitset::new_range(position, n_items);
            let list = self.channels.borrow();
            let selection = self.selected.borrow();
            let Some(selection) = selection.as_ref() else {
                return result;
            };

            let index: Option<u32> = list
                .iter()
                .position(|v| v.id() == selection.id())
                .and_then(|v| v.try_into().ok());

            if let Some(index) = index {
                if position <= index && index < position + n_items {
                    result.add(position);
                }
            }
            result
        }
    }
}
