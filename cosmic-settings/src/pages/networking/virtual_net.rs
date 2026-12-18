// Copyright 2026 System76 <info@system76.com>
// SPDX-License-Identifier: GPL-3.0-only

//! Virtual networks (VLAN / bond / bridge / team) — reached from Network Advanced.
//!
//! Lists matching NM devices and saved profiles. Typed create/edit can follow
//! the mobile editor pattern later.

use std::sync::Arc;

use anyhow::Context;
use cosmic::widget::{self, column};
use cosmic::{Apply, Element, Task};
use cosmic_settings_page::{self as page, Section, section};
use futures::{SinkExt, StreamExt};

use super::backend as network_manager;
use super::backend::devices::{DeviceState, DeviceType, KnownDeviceConnection};

fn is_virtual_type(connection_type: &str) -> bool {
    matches!(
        connection_type,
        "vlan" | "bond" | "bridge" | "team" | "macvlan"
    )
}

fn is_virtual_device(device_type: DeviceType) -> bool {
    device_type.is_virtual_network()
}

#[derive(Clone, Debug)]
pub enum Message {
    Error(String),
    NetworkManager(network_manager::Event),
    NetworkManagerConnect(nmrs::NetworkManager),
    SavedConnections(Vec<KnownDeviceConnection>),
    SelectDevice(Arc<network_manager::devices::DeviceInfo>),
    UpdateDevices(Vec<network_manager::devices::DeviceInfo>),
}

impl From<Message> for crate::app::Message {
    fn from(message: Message) -> Self {
        crate::pages::Message::VirtualNet(message).into()
    }
}

impl From<Message> for crate::pages::Message {
    fn from(message: Message) -> Self {
        crate::pages::Message::VirtualNet(message)
    }
}

#[derive(Debug)]
struct NmState {
    conn: nmrs::NetworkManager,
    devices: Vec<Arc<network_manager::devices::DeviceInfo>>,
    saved: Vec<KnownDeviceConnection>,
}

#[derive(Debug, Default)]
pub struct Page {
    entity: page::Entity,
    nm_task: Option<tokio::sync::oneshot::Sender<()>>,
    nm_state: Option<NmState>,
    active_device: Option<Arc<network_manager::devices::DeviceInfo>>,
}

impl page::AutoBind<crate::pages::Message> for Page {}

impl page::Page<crate::pages::Message> for Page {
    fn set_id(&mut self, entity: page::Entity) {
        self.entity = entity;
    }

    fn info(&self) -> page::Info {
        page::Info::new("virtual-networks", "network-wired-symbolic")
            .title(fl!("virtual-networks"))
            .description(fl!("xdg-entry-virtual-networks-comment"))
    }

    fn content(
        &self,
        sections: &mut slotmap::SlotMap<section::Entity, Section<crate::pages::Message>>,
    ) -> Option<page::Content> {
        Some(vec![sections.insert(profiles_view())])
    }

    fn on_enter(&mut self) -> Task<crate::pages::Message> {
        if self.nm_task.is_none() {
            return cosmic::task::future(async move {
                nmrs::NetworkManager::new()
                    .await
                    .context("failed to connect to NetworkManager")
                    .map_or_else(
                        |why| Message::Error(why.to_string()),
                        Message::NetworkManagerConnect,
                    )
                    .apply(crate::pages::Message::VirtualNet)
            });
        }
        Task::none()
    }

    fn on_leave(&mut self) -> Task<crate::pages::Message> {
        self.active_device = None;
        self.nm_state = None;
        if let Some(cancel) = self.nm_task.take() {
            _ = cancel.send(());
        }
        Task::none()
    }
}

impl Page {
    pub fn update(&mut self, message: Message) -> Task<crate::app::Message> {
        match message {
            Message::Error(why) => tracing::error!(why),
            Message::SelectDevice(device) => self.active_device = Some(device),
            Message::UpdateDevices(devices) => {
                if let Some(state) = self.nm_state.as_mut() {
                    state.devices = devices.into_iter().map(Arc::new).collect();
                }
            }
            Message::SavedConnections(saved) => {
                if let Some(state) = self.nm_state.as_mut() {
                    state.saved = saved;
                }
            }
            Message::NetworkManagerConnect(conn) => return self.connect(conn),
            Message::NetworkManager(network_manager::Event::Init { conn, .. }) => {
                self.nm_state = Some(NmState {
                    conn: conn.clone(),
                    devices: Vec::new(),
                    saved: Vec::new(),
                });
                return refresh(conn);
            }
            Message::NetworkManager(
                network_manager::Event::ActiveConns | network_manager::Event::Devices,
            ) => {
                if let Some(NmState { ref conn, .. }) = self.nm_state {
                    return refresh(conn.clone());
                }
            }
            Message::NetworkManager(_) => {}
        }
        Task::none()
    }

    fn connect(&mut self, conn: nmrs::NetworkManager) -> Task<crate::app::Message> {
        if self.nm_task.is_none() {
            let (canceller, task) =
                crate::utils::forward_event_loop(move |mut sender| async move {
                    let (tx, mut rx) = futures::channel::mpsc::channel(1);
                    let watchers = std::pin::pin!(async move {
                        network_manager::watch(conn, tx).await;
                    });
                    let forwarder = std::pin::pin!(async move {
                        while let Some(message) = rx.next().await {
                            _ = sender
                                .send(crate::pages::Message::VirtualNet(
                                    Message::NetworkManager(message),
                                ))
                                .await;
                        }
                    });
                    futures::future::select(watchers, forwarder).await;
                });
            self.nm_task = Some(canceller);
            return task.map(crate::app::Message::from);
        }
        Task::none()
    }
}

fn profiles_view() -> Section<crate::pages::Message> {
    Section::default().view::<Page>(move |_binder, page, _section| {
        let Some(ref nm_state) = page.nm_state else {
            return cosmic::widget::space().into();
        };
        let spacing = cosmic::theme::spacing();
        let mut view = column::with_capacity(4).spacing(spacing.space_l);

        let devices: Vec<_> = nm_state
            .devices
            .iter()
            .filter(|d| is_virtual_device(d.device_type))
            .collect();

        if !devices.is_empty() {
            let mut section =
                widget::settings::section().title(fl!("virtual-networks", "devices"));
            for device in &devices {
                let state = device_state_label(device.state);
                section = section.add(widget::settings::item(
                    format!(
                        "{} ({})",
                        device.interface,
                        device_type_label(device.device_type)
                    ),
                    widget::text::body(state),
                ));
            }
            view = view.push(section);
        }

        if !nm_state.saved.is_empty() {
            let mut section =
                widget::settings::section().title(fl!("virtual-networks", "connections"));
            for conn in &nm_state.saved {
                section = section.add(widget::settings::item(
                    conn.id.as_str(),
                    widget::text::caption(conn.uuid.as_ref()),
                ));
            }
            view = view.push(section);
        }

        if devices.is_empty() && nm_state.saved.is_empty() {
            view = view.push(widget::text::body(fl!("virtual-networks", "empty")));
        }

        Element::from(view).map(crate::pages::Message::VirtualNet)
    })
}

fn device_type_label(device_type: DeviceType) -> &'static str {
    match device_type {
        DeviceType::Vlan => "VLAN",
        DeviceType::Bond => "Bond",
        DeviceType::Bridge => "Bridge",
        DeviceType::Team => "Team",
        _ => "Virtual",
    }
}

fn device_state_label(state: DeviceState) -> String {
    match state {
        DeviceState::Activated => fl!("network-device-state", "activated"),
        DeviceState::Disconnected => fl!("network-device-state", "disconnected"),
        DeviceState::Unavailable => fl!("network-device-state", "unavailable"),
        DeviceState::Unmanaged => fl!("network-device-state", "unmanaged"),
        _ => fl!("network-device-state", "unknown"),
    }
}

fn refresh(conn: nmrs::NetworkManager) -> Task<crate::app::Message> {
    cosmic::Task::batch(vec![
        cosmic::task::future({
            let conn = conn.clone();
            async move {
                let filter = |device_type: network_manager::devices::DeviceType| {
                    device_type.is_virtual_network()
                };
                match network_manager::devices::list(&conn, filter).await {
                    Ok(devices) => Message::UpdateDevices(devices),
                    Err(why) => Message::Error(why.to_string()),
                }
            }
        }),
        cosmic::task::future(async move {
            match conn.list_saved_connections_brief().await {
                Ok(list) => Message::SavedConnections(
                    list.into_iter()
                        .filter(|c| is_virtual_type(&c.connection_type))
                        .map(|c| KnownDeviceConnection {
                            id: c.id,
                            uuid: Arc::from(c.uuid.as_str()),
                        })
                        .collect(),
                ),
                Err(why) => Message::Error(why.to_string()),
            }
        }),
    ])
}
