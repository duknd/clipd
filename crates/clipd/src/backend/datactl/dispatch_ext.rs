// SPDX-License-Identifier: GPL-3.0-or-later

//! `ext-data-control-v1` Wayland protocol dispatches.

use std::sync::{Arc, Mutex};

use log::warn;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::{self, ExtDataControlManagerV1},
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};

use super::watch::OfferCollector;
use super::{handle_selection_offer, WaylandState};

impl Dispatch<ExtDataControlManagerV1, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &ExtDataControlManagerV1,
        _: ext_data_control_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_device_v1::Event::DataOffer { id } => {
                state.ext_offers.insert(
                    id.id().protocol_id(),
                    Arc::new(Mutex::new(OfferCollector::default())),
                );
            }
            ext_data_control_device_v1::Event::Selection { id } => {
                let Some(offer) = id else { return };
                let oid = offer.id().protocol_id();
                let collector = state.ext_offers.remove(&oid);
                handle_selection_offer(state, collector, |mime, fd| offer.receive(mime, fd));
                offer.destroy();
            }
            ext_data_control_device_v1::Event::Finished => {
                warn!("ext-data-control device finished");
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(WaylandState, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ())
    ]);
}

impl Dispatch<ExtDataControlOfferV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        offer: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event {
            if let Some(c) = state.ext_offers.get(&offer.id().protocol_id()) {
                if let Ok(mut g) = c.lock() {
                    g.push_mime(mime_type);
                }
            }
        }
    }
}

impl Dispatch<ExtDataControlSourceV1, u64> for WaylandState {
    fn event(
        state: &mut Self,
        src: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        &gen: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_source_v1::Event::Send { mime_type, fd } => {
                state.source_state.handle_send(gen, &mime_type, fd);
            }
            ext_data_control_source_v1::Event::Cancelled => {
                if state.source_state.cancel_if_matches(gen) {
                    state.ext_source = None;
                }
                src.destroy();
            }
            _ => {}
        }
    }
}
