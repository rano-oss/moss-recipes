// Copyright 2026 System76 <info@system76.com>
// SPDX-License-Identifier: GPL-3.0-only

//! Advanced networking hub: Mobile Broadband, Bluetooth Network, Virtual Networks.

use std::sync::Arc;

use anyhow::Context;
use cosmic::{Apply, Element, Task, widget};
use cosmic_settings_page::{self as page, Section, section};
use futures::{SinkExt, StreamExt};
use slotmap::SlotMap;

use super::backend as network_manager;
use super::backend::devices::{DeviceState, DeviceType};
use super::{bt_network, mobile, virtual_net};

#[derive(Debug, Default)]
pub struct Page {
    entity: page::Entity,
    nm_task: Option<tokio::sync::oneshot::Sender<()>>,
    devices: Vec<Arc<network_manager::devices::DeviceInfo>>,
    bt_network: page::Entity,
    mobile: page::Entity,
    virtual_net: page::Entity,
}

#[derive(Debug, Clone)]
pub enum Message {
    Error(String),
    NetworkManagerConnect(nmrs::NetworkManager),
    OpenPage {
        page: page::Entity,
        device: Option<Arc<network_manager::devices::DeviceInfo>>,
    },
    UpdateDevices(Vec<Arc<network_manager::devices::DeviceInfo>>),
}

impl From<Message> for crate::app::Message {
    fn from(message: Message) -> Self {
        crate::pages::Message::NetworkingAdvanced(message).into()
    }
}

impl From<Message> for crate::pages::Message {
    fn from(message: Message) -> Self {
        crate::pages::Message::NetworkingAdvanced(message)
    }
}

fn device_state_label(state: DeviceState) -> String {
    match state {
        DeviceState::Activated => fl!("network-device-state", "activated"),
        DeviceState::Config => fl!("network-device-state", "config"),
        DeviceState::Deactivating => fl!("network-device-state", "deactivating"),
        DeviceState::Disconnected => fl!("network-device-state", "disconnected"),
        DeviceState::Failed => fl!("network-device-state", "failed"),
        DeviceState::IpCheck => fl!("network-device-state", "ip-check"),
        DeviceState::IpConfig => fl!("network-device-state", "ip-config"),
        DeviceState::NeedAuth => fl!("network-device-state", "need-auth"),
        DeviceState::Prepare => fl!("network-device-state", "prepare"),
        DeviceState::Secondaries => fl!("network-device-state", "secondaries"),
        DeviceState::Unavailable => fl!("network-device-state", "unavailable"),
        DeviceState::Unknown | DeviceState::Other(_) => fl!("network-device-state", "unknown"),
        DeviceState::Unmanaged => fl!("network-device-state", "unmanaged"),
    }
}

impl page::Page<crate::pages::Message> for Page {
    fn set_id(&mut self, entity: page::Entity) {
        self.entity = entity;
    }

    fn info(&self) -> page::Info {
        page::Info::new("network-advanced", "preferences-system-details-symbolic")
            .title(fl!("network-advanced"))
            .description(fl!("xdg-entry-network-advanced-comment"))
    }

    fn content(
        &self,
        sections: &mut SlotMap<section::Entity, Section<crate::pages::Message>>,
    ) -> Option<page::Content> {
        crate::slab!(descriptions {
            mobile_desc = fl!("xdg-entry-mobile-comment");
            bt_desc = fl!("xdg-entry-bluetooth-network-comment");
            virtual_desc = fl!("xdg-entry-virtual-networks-comment");
        });

        let device_list = Section::default().descriptions(descriptions).view::<Self>(
            move |_binder, page, section| {
                let descs = &section.descriptions;

                let mobile_devices: Vec<_> = page
                    .devices
                    .iter()
                    .filter(|device| device.device_type == DeviceType::Modem)
                    .collect();
                let multiple_mobile_adapters = mobile_devices.len() > 1;

                let mobile_rows: Vec<_> = if mobile_devices.is_empty() {
                    vec![crate::widget::page_list_item(
                        fl!("mobile-broadband"),
                        &descs[mobile_desc],
                        "",
                        "preferences-mobile-broadband-symbolic",
                        Message::OpenPage {
                            page: page.mobile,
                            device: None,
                        },
                    )]
                } else {
                    mobile_devices
                        .iter()
                        .map(|device| {
                            crate::widget::page_list_item(
                                if multiple_mobile_adapters {
                                    fl!(
                                        "mobile-broadband",
                                        "adapter",
                                        id = device.interface.as_str()
                                    )
                                } else {
                                    fl!("mobile-broadband")
                                },
                                if multiple_mobile_adapters {
                                    ""
                                } else {
                                    &descs[mobile_desc]
                                },
                                device_state_label(device.state),
                                "preferences-mobile-broadband-symbolic",
                                Message::OpenPage {
                                    page: page.mobile,
                                    device: Some((*device).clone()),
                                },
                            )
                        })
                        .collect()
                };

                let list = mobile_rows
                    .into_iter()
                    .chain(Some(crate::widget::page_list_item(
                        fl!("bluetooth-network"),
                        &descs[bt_desc],
                        "",
                        "preferences-bluetooth-symbolic",
                        Message::OpenPage {
                            page: page.bt_network,
                            device: None,
                        },
                    )))
                    .chain(Some(crate::widget::page_list_item(
                        fl!("virtual-networks"),
                        &descs[virtual_desc],
                        "",
                        "network-wired-symbolic",
                        Message::OpenPage {
                            page: page.virtual_net,
                            device: None,
                        },
                    )))
                    .fold(widget::column([]), |column, item| column.push(item))
                    .spacing(cosmic::theme::active().cosmic().spacing.space_s);

                Element::from(list).map(crate::pages::Message::NetworkingAdvanced)
            },
        );

        Some(vec![sections.insert(device_list)])
    }

    fn on_enter(&mut self) -> Task<crate::pages::Message> {
        if self.nm_task.is_none() {
            return Task::future(async move {
                nmrs::NetworkManager::new()
                    .await
                    .context("failed to connect to NetworkManager")
                    .map_or_else(
                        |why| Message::Error(why.to_string()),
                        Message::NetworkManagerConnect,
                    )
                    .apply(crate::pages::Message::NetworkingAdvanced)
            });
        }

        Task::none()
    }

    fn on_leave(&mut self) -> Task<crate::pages::Message> {
        self.devices = Vec::new();

        if let Some(cancel) = self.nm_task.take() {
            _ = cancel.send(());
        }

        Task::none()
    }
}

impl page::AutoBind<crate::pages::Message> for Page {
    fn sub_pages(
        mut page: cosmic_settings_page::Insert<crate::pages::Message>,
    ) -> cosmic_settings_page::Insert<crate::pages::Message> {
        let bt_network = page.sub_page_with_id::<bt_network::Page>();
        let mobile = page.sub_page_with_id::<mobile::Page>();
        let virtual_net = page.sub_page_with_id::<virtual_net::Page>();

        let model = page.model.page_mut::<Self>().unwrap();
        model.bt_network = bt_network;
        model.mobile = mobile;
        model.virtual_net = virtual_net;

        page
    }
}

impl Page {
    pub fn update(&mut self, message: Message) -> Task<crate::app::Message> {
        let span = tracing::span!(tracing::Level::INFO, "networking::advanced::update");
        let _span = span.enter();

        match message {
            Message::NetworkManagerConnect(conn) => {
                return self.connect(conn);
            }

            Message::Error(why) => {
                tracing::error!(why);
            }

            Message::OpenPage { page, device } => {
                let mut tasks = Vec::<Task<crate::app::Message>>::new();

                tasks.push(cosmic::task::message(crate::app::Message::Page(page)));

                if let Some(device) = device {
                    tasks.push(cosmic::task::message(crate::app::Message::PageMessage(
                        crate::pages::Message::Mobile(mobile::Message::SelectDevice(device)),
                    )));
                }

                return Task::batch(tasks);
            }

            Message::UpdateDevices(devices) => {
                self.devices = devices;
            }
        }

        Task::none()
    }

    fn connect(&mut self, nm: nmrs::NetworkManager) -> Task<crate::app::Message> {
        if self.nm_task.is_none() {
            let (canceller, task) =
                crate::utils::forward_event_loop(move |mut sender| async move {
                    async fn refresh(
                        nm: &nmrs::NetworkManager,
                        sender: &mut futures::channel::mpsc::Sender<crate::pages::Message>,
                    ) {
                        match network_manager::devices::list(nm, |_| true).await {
                            Ok(devices) => {
                                _ = sender
                                    .send(crate::pages::Message::NetworkingAdvanced(
                                        Message::UpdateDevices(
                                            devices.into_iter().map(Arc::new).collect(),
                                        ),
                                    ))
                                    .await;
                            }
                            Err(why) => {
                                _ = sender
                                    .send(crate::pages::Message::NetworkingAdvanced(
                                        Message::Error(why.to_string()),
                                    ))
                                    .await;
                            }
                        }
                    }

                    refresh(&nm, &mut sender).await;

                    let Ok(events) = nm.network_events().await else {
                        return futures::future::pending().await;
                    };
                    let devices_changed = events.filter_map(|event| async {
                        match event {
                            Ok(nmrs::NetworkEvent::DeviceChanged { .. })
                            | Ok(nmrs::NetworkEvent::SettingsChanged(_))
                            | Ok(nmrs::NetworkEvent::NetworkManagerRestarted) => Some(()),
                            Ok(_) => None,
                            Err(why) => {
                                tracing::error!(%why, "network event error");
                                None
                            }
                        }
                    });
                    futures::pin_mut!(devices_changed);

                    while devices_changed.next().await.is_some() {
                        refresh(&nm, &mut sender).await;
                    }
                });

            self.nm_task = Some(canceller);
            return task.map(crate::app::Message::from);
        }

        Task::none()
    }
}
