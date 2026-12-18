// Copyright 2024 System76 <info@system76.com>
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;
use std::sync::Arc;

use anyhow::Context;
use cosmic::iced::core::text::Wrapping;
use cosmic::iced::{Alignment, Length};
use cosmic::widget::space::horizontal as horizontal_space;
use cosmic::widget::{self, icon};
use cosmic::{Apply, Element, Task};
use cosmic_settings_page::{self as page, Section, section};
use futures::{SinkExt, StreamExt};

use super::backend as network_manager;
use super::backend::devices::{DeviceState, KnownDeviceConnection};
use super::connection_editor::{
    self, ConnectionKind, EditorAction, EditorForm, EditorMessage, EditorPanel, form_for_create,
    form_from_saved_uuid,
};

pub type ConnectionId = Arc<str>;

#[derive(Clone, Debug)]
pub enum Message {
    /// Activate a connection
    Activate(ConnectionId),
    /// Open the native add-profile editor.
    AddNetwork,
    /// Cancels an active dialog.
    CancelDialog,
    /// Deactivate a connection.
    Deactivate(ConnectionId),
    /// An error occurred.
    Error(String),
    /// Native connection editor messages.
    Editor(EditorMessage),
    /// Loaded a profile into the editor.
    EditorLoaded(Result<EditorForm, String>),
    /// Finished saving a profile from the editor.
    EditorSaved(Result<(), String>),
    /// Leave the connection editor nested view.
    CloseEditor,
    /// An update from the network manager daemon
    NetworkManager(network_manager::Event),
    /// Successfully connected to NetworkManager.
    NetworkManagerConnect(nmrs::NetworkManager),
    /// Refresh devices and their connection profiles
    Refresh,
    /// Create a dialog to ask for confirmation of removal.
    RemoveProfileRequest(ConnectionId),
    /// Remove a connection profile
    RemoveProfile(ConnectionId),
    /// Saved gsm/cdma connection profiles from NetworkManager.
    SavedConnections(Vec<KnownDeviceConnection>),
    /// Selects a device to display connections from
    SelectDevice(Arc<network_manager::devices::DeviceInfo>),
    /// Opens settings page for the access point.
    Settings(ConnectionId),
    /// Update the devices lists
    UpdateDevices(Vec<network_manager::devices::DeviceInfo>),
    /// Display more options for an access point
    ViewMore(Option<ConnectionId>),
}

impl From<Message> for crate::app::Message {
    fn from(message: Message) -> Self {
        crate::pages::Message::Mobile(message).into()
    }
}

impl From<Message> for crate::pages::Message {
    fn from(message: Message) -> Self {
        crate::pages::Message::Mobile(message)
    }
}

pub type InterfaceId = String;

#[derive(Clone, Debug, Eq, PartialEq)]
enum MobileDialog {
    RemoveProfile(ConnectionId),
}

#[derive(Debug, Default)]
pub struct Page {
    entity: page::Entity,
    nm_task: Option<tokio::sync::oneshot::Sender<()>>,
    nm_state: Option<NmState>,
    dialog: Option<MobileDialog>,
    /// When defined, displays connections for the specific device.
    active_device: Option<Arc<network_manager::devices::DeviceInfo>>,
    /// Tracks which connections are in the act of connecting.
    connecting: BTreeSet<ConnectionId>,
    /// Displays a popup when set.
    view_more_popup: Option<ConnectionId>,
    /// Withhold device update if the view more popup is shown.
    withheld_devices: Option<Vec<Arc<network_manager::devices::DeviceInfo>>>,
    /// Saved gsm/cdma profiles, including those not bound to the active device.
    saved_connections: Vec<KnownDeviceConnection>,
    /// Withhold saved connections update if the view more popup is shown.
    withheld_saved_conns: Option<Vec<KnownDeviceConnection>>,
    /// Native connection editor drawer state
    editor: Option<EditorForm>,
}

#[derive(Debug)]
pub struct NmState {
    conn: nmrs::NetworkManager,
    sender: futures::channel::mpsc::UnboundedSender<network_manager::Request>,
    devices: Vec<Arc<network_manager::devices::DeviceInfo>>,
}

impl page::AutoBind<crate::pages::Message> for Page {}

impl page::Page<crate::pages::Message> for Page {
    fn set_id(&mut self, entity: page::Entity) {
        self.entity = entity;
    }

    fn info(&self) -> cosmic_settings_page::Info {
        page::Info::new("mobile-broadband", "preferences-mobile-broadband-symbolic")
            .title(fl!("mobile-broadband"))
            .description(fl!("xdg-entry-mobile-comment"))
    }

    fn content(
        &self,
        sections: &mut slotmap::SlotMap<section::Entity, Section<crate::pages::Message>>,
    ) -> Option<page::Content> {
        Some(vec![sections.insert(devices_view())])
    }

    fn dialog(&'_ self) -> Option<Element<'_, crate::pages::Message>> {
        self.dialog.as_ref().map(|dialog| match dialog {
            MobileDialog::RemoveProfile(uuid) => {
                let primary_action = widget::button::destructive(fl!("remove"))
                    .on_press(Message::RemoveProfile(uuid.clone()));

                let secondary_action =
                    widget::button::standard(fl!("cancel")).on_press(Message::CancelDialog);

                widget::dialog()
                    .title(fl!("remove-connection-dialog"))
                    .icon(icon::from_name("dialog-information").size(64))
                    .body(fl!("remove-connection-dialog", "mobile-description"))
                    .primary_action(primary_action)
                    .secondary_action(secondary_action)
                    .apply(Element::from)
                    .map(crate::pages::Message::Mobile)
            }
        })
    }

    fn header(&self) -> Option<Element<'_, crate::pages::Message>> {
        let form = self.editor.as_ref()?;
        let title = form.header_title();
        let parent = form.header_parent();
        let on_press = if form.panel != EditorPanel::Main {
            Message::Editor(EditorMessage::ClosePanel)
        } else {
            Message::CloseEditor
        };
        Some(crate::widget::sub_page_header(
            title,
            parent,
            on_press.into(),
        ))
    }

    fn on_enter(&mut self) -> cosmic::Task<crate::pages::Message> {
        if self.nm_task.is_none() {
            return cosmic::task::future(async move {
                nmrs::NetworkManager::new()
                    .await
                    .context("failed to connect to NetworkManager")
                    .map_or_else(
                        |why| Message::Error(why.to_string()),
                        Message::NetworkManagerConnect,
                    )
                    .apply(crate::pages::Message::Mobile)
            });
        }

        Task::none()
    }

    fn on_leave(&mut self) -> Task<crate::pages::Message> {
        self.active_device = None;
        self.view_more_popup = None;
        self.nm_state = None;
        self.withheld_devices = None;
        self.withheld_saved_conns = None;
        self.saved_connections.clear();
        self.connecting.clear();
        self.editor = None;

        if let Some(cancel) = self.nm_task.take() {
            _ = cancel.send(());
        }

        Task::none()
    }

    fn title(&self) -> Option<&str> {
        self.active_device
            .as_ref()
            .map(|device| device.interface.as_str())
    }
}

impl Page {
    pub fn update(&mut self, message: Message) -> Task<crate::app::Message> {
        let span = tracing::span!(tracing::Level::INFO, "mobile::update");
        let _span = span.enter();

        match message {
            Message::NetworkManager(network_manager::Event::RequestResponse {
                req,
                state: _,
                success,
            }) => {
                if !success {
                    tracing::error!(request = ?req, "network-manager request failed");
                }

                if let Some(NmState { ref conn, .. }) = self.nm_state {
                    let conn = conn.clone();
                    return cosmic::Task::batch(vec![
                        update_devices(conn.clone()),
                        load_saved_connections(conn),
                    ]);
                }
            }

            Message::UpdateDevices(devices) => {
                self.update_devices(devices);
            }

            Message::SavedConnections(connections) => {
                self.update_saved_connections(connections);
            }

            Message::SelectDevice(device) => {
                self.active_device = Some(device);
            }

            Message::NetworkManager(
                network_manager::Event::ActiveConns | network_manager::Event::Devices,
            ) => {
                if let Some(NmState { ref conn, .. }) = self.nm_state {
                    return cosmic::Task::batch(vec![
                        update_devices(conn.clone()),
                        load_saved_connections(conn.clone()),
                    ]);
                }
            }

            Message::NetworkManager(network_manager::Event::Init {
                conn,
                sender,
                state: _,
            }) => {
                self.nm_state = Some(NmState {
                    conn: conn.clone(),
                    sender,
                    devices: Vec::new(),
                });

                return cosmic::Task::batch(vec![
                    update_devices(conn.clone()),
                    load_saved_connections(conn),
                ]);
            }

            Message::NetworkManager(_event) => (),

            Message::AddNetwork => {
                self.editor = Some(form_for_create(ConnectionKind::Mobile));
            }
            Message::CloseEditor => {
                self.editor = None;
            }

            Message::Activate(uuid) => {
                self.close_popup_and_apply_updates();

                if let Some(NmState {
                    ref devices,
                    ref sender,
                    ..
                }) = self.nm_state
                {
                    for device in devices {
                        let device_conn = device
                            .available_connections
                            .iter()
                            .find(|conn| conn.uuid.as_ref() == uuid.as_ref());

                        if let Some(device_conn) = device_conn {
                            let device_path = device.path.clone();
                            let conn_path = device_conn.path.clone();

                            _ = sender.unbounded_send(network_manager::Request::Activate(
                                device_path,
                                conn_path,
                            ));

                            break;
                        }
                    }
                }
            }

            Message::Deactivate(uuid) => {
                self.close_popup_and_apply_updates();
                if let Some(NmState { ref sender, .. }) = self.nm_state {
                    _ = sender.unbounded_send(network_manager::Request::Deactivate(uuid));
                }
            }

            Message::RemoveProfileRequest(uuid) => {
                self.view_more_popup = None;
                self.dialog = Some(MobileDialog::RemoveProfile(uuid));
            }

            Message::RemoveProfile(uuid) => {
                self.dialog = None;
                self.close_popup_and_apply_updates();
                if let Some(NmState { ref sender, .. }) = self.nm_state {
                    _ = sender.unbounded_send(network_manager::Request::Remove(uuid));
                }
            }

            Message::ViewMore(uuid) => {
                self.view_more_popup = uuid;
                if self.view_more_popup.is_none() {
                    self.close_popup_and_apply_updates();
                }
            }

            Message::Settings(uuid) => {
                self.close_popup_and_apply_updates();
                let Some(nm) = self.nm_state.as_ref() else {
                    return Task::none();
                };
                let conn = nm.conn.clone();
                return cosmic::task::future(async move {
                    Message::EditorLoaded(form_from_saved_uuid(&conn, uuid.as_ref()).await)
                });
            }
            Message::EditorLoaded(result) => match result {
                Ok(form) => {
                    self.editor = Some(form);
                }
                Err(why) => {
                    tracing::error!(why, "failed to load mobile connection for editor");
                    self.editor = None;
                }
            },
            Message::Editor(message) => {
                let Some(form) = self.editor.as_mut() else {
                    return Task::none();
                };
                match connection_editor::apply_message(form, message) {
                    EditorAction::None => {}
                    EditorAction::Cancel => {
                        self.editor = None;
                    }
                    EditorAction::Save => return self.save_editor(),
                    EditorAction::Browse(target) => {
                        return connection_editor::browse_file_task(target)
                            .map(Message::Editor)
                            .map(crate::app::Message::from);
                    }
                }
            }
            Message::EditorSaved(result) => {
                if let Some(form) = self.editor.as_mut() {
                    form.saving = false;
                }
                match result {
                    Ok(()) => {
                        self.editor = None;
                        if let Some(NmState { ref conn, .. }) = self.nm_state {
                            return cosmic::Task::batch(vec![
                                update_devices(conn.clone()),
                                load_saved_connections(conn.clone()),
                            ]);
                        }
                    }
                    Err(why) => {
                        if let Some(form) = self.editor.as_mut() {
                            form.error = Some(why);
                        }
                    }
                }
            }

            Message::Refresh => {
                if let Some(NmState { ref conn, .. }) = self.nm_state {
                    return cosmic::Task::batch(vec![
                        update_devices(conn.clone()),
                        load_saved_connections(conn.clone()),
                    ]);
                }
            }

            Message::CancelDialog => {
                self.dialog = None;
            }

            Message::Error(why) => {
                tracing::error!(why);
            }

            Message::NetworkManagerConnect(conn) => {
                return self.connect(conn);
            }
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
                                .send(crate::pages::Message::Mobile(Message::NetworkManager(
                                    message,
                                )))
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

    /// Closes the view more popup and applies any withheld updates.
    fn close_popup_and_apply_updates(&mut self) {
        self.view_more_popup = None;
        if let Some(ref mut nm_state) = self.nm_state {
            if let Some(devices) = self.withheld_devices.take() {
                nm_state.devices = devices;
            }
        }

        if let Some(saved) = self.withheld_saved_conns.take() {
            self.saved_connections = saved;
        }

        self.update_active_device();
    }

    fn update_active_device(&mut self) {
        if let Some((nm_state, active)) = self.nm_state.as_ref().zip(self.active_device.as_ref()) {
            self.active_device = nm_state
                .devices
                .iter()
                .find(|device| device.path == active.path)
                .map(Arc::clone);
        }
    }

    /// Withholds updates if the view more popup is displayed.
    fn update_devices(&mut self, devices: Vec<network_manager::devices::DeviceInfo>) {
        if let Some(ref mut nm_state) = self.nm_state {
            let devices = devices.into_iter().map(Arc::new).collect();
            if self.view_more_popup.is_some() {
                self.withheld_devices = Some(devices);
            } else {
                nm_state.devices = devices;
            }
        }

        self.update_active_device();
    }

    fn update_saved_connections(&mut self, connections: Vec<KnownDeviceConnection>) {
        if self.view_more_popup.is_some() {
            self.withheld_saved_conns = Some(connections);
        } else {
            self.saved_connections = connections;
        }
    }

    fn save_editor(&mut self) -> Task<crate::app::Message> {
        let Some(form) = self.editor.as_mut() else {
            return Task::none();
        };
        let Some(nm) = self.nm_state.as_ref() else {
            form.error = Some(fl!("connection-editor", "save-failed"));
            return Task::none();
        };

        form.error = None;
        form.saving = true;
        let form = form.clone();
        let conn = nm.conn.clone();

        cosmic::task::future(async move {
            let result = match &form.mode {
                connection_editor::EditorMode::Create => {
                    match connection_editor::build_create_settings(&form) {
                        Ok(settings) => conn
                            .add_connection(settings)
                            .await
                            .map(|_| ())
                            .map_err(|err| err.to_string()),
                        Err(err) => Err(err.message()),
                    }
                }
                connection_editor::EditorMode::Edit { uuid } => {
                    match connection_editor::build_settings_patch(&form) {
                        Ok(patch) => conn
                            .update_saved_connection(uuid, patch)
                            .await
                            .map_err(|err| err.to_string()),
                        Err(err) => Err(err.message()),
                    }
                }
            };
            Message::EditorSaved(result)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn connections_section<'a>(
        &'a self,
        spacing: cosmic::cosmic_theme::Spacing,
        connect_txt: &'a str,
        connected_txt: &'a str,
        disconnect_txt: &'a str,
        remove_txt: &'a str,
        settings_txt: &'a str,
        header_txt: &'a str,
        unplugged_txt: &'a str,
        connections: impl Iterator<Item = &'a KnownDeviceConnection>,
        device: Option<&'a network_manager::devices::DeviceInfo>,
    ) -> Element<'a, Message> {
        let connections: Vec<_> = connections.collect();
        let has_multiple_connection_profiles = connections.len() > 1;

        connections.into_iter().fold(
            widget::settings::section().title(header_txt.to_string()),
            |networks, connection| {
                let is_connected = device
                    .and_then(|device| device.active_connection.as_ref())
                    .is_some_and(|(active, _)| active.uuid.as_ref() == connection.uuid.as_ref());

                let (connect_txt, connect_msg) = if is_connected {
                    (connected_txt, None)
                } else if device.is_some_and(|device| device.state == DeviceState::Unavailable) {
                    (unplugged_txt, None)
                } else if device.is_some() {
                    (
                        connect_txt,
                        Some(Message::Activate(connection.uuid.clone())),
                    )
                } else {
                    (connect_txt, None)
                };

                let identifier = widget::text::body(&connection.id).wrapping(Wrapping::Glyph);

                let connect: Element<'_, Message> = if let Some(msg) = connect_msg {
                    widget::button::text(connect_txt).on_press(msg).into()
                } else {
                    widget::text::body(connect_txt)
                        .align_y(Alignment::Center)
                        .into()
                };

                let view_more_button =
                    widget::button::icon(widget::icon::from_name("view-more-symbolic"));

                let view_more: Option<Element<_>> = if self
                    .view_more_popup
                    .as_deref()
                    .is_some_and(|id| id == connection.uuid.as_ref())
                {
                    widget::popover(view_more_button.on_press(Message::ViewMore(None)))
                        .position(widget::popover::Position::Bottom)
                        .on_close(Message::ViewMore(None))
                        .popup(
                            widget::column::with_capacity(3)
                                .push_maybe(is_connected.then(|| {
                                    popup_button(
                                        Message::Deactivate(connection.uuid.clone()),
                                        disconnect_txt,
                                    )
                                }))
                                .push(popup_button(
                                    Message::Settings(connection.uuid.clone()),
                                    settings_txt,
                                ))
                                .push_maybe(has_multiple_connection_profiles.then(|| {
                                    popup_button(
                                        Message::RemoveProfileRequest(connection.uuid.clone()),
                                        remove_txt,
                                    )
                                }))
                                .width(Length::Fixed(200.0))
                                .apply(widget::container)
                                .padding(cosmic::theme::spacing().space_xxs)
                                .class(cosmic::theme::Container::Dropdown),
                        )
                        .apply(|e| Some(Element::from(e)))
                } else {
                    view_more_button
                        .on_press(Message::ViewMore(Some(connection.uuid.clone())))
                        .apply(|e| Some(Element::from(e)))
                };

                let controls = widget::row::with_capacity(2)
                    .push(connect)
                    .push_maybe(view_more)
                    .align_y(Alignment::Center)
                    .spacing(spacing.space_xxs);

                let widget = widget::settings::item_row(vec![
                    identifier.into(),
                    horizontal_space().into(),
                    controls.into(),
                ]);

                networks.add(widget)
            },
        )
        .into()
    }
}

fn devices_view() -> Section<crate::pages::Message> {
    crate::slab!(descriptions {
        mobile_conns_txt = fl!("mobile-broadband", "connections");
        remove_txt = fl!("mobile-broadband", "remove");
        connect_txt = fl!("connect");
        connected_txt = fl!("connected");
        settings_txt = fl!("settings");
        disconnect_txt = fl!("disconnect");
        unplugged_txt = fl!("network-device-state", "unplugged");
    });

    Section::default()
        .descriptions(descriptions)
        .view::<Page>(move |_binder, page, section| {
            if let Some(form) = page.editor.as_ref() {
                return connection_editor::page_content(form, Message::Editor)
                    .map(crate::pages::Message::Mobile);
            }

            let Some(ref nm_state) = page.nm_state else {
                return cosmic::widget::space().into();
            };

            let spacing = cosmic::theme::spacing();

            let mut view = widget::column::with_capacity(4);

            // Displays device connections if a device is selected, or only device exists.
            let active_device = page
                .active_device
                .as_ref()
                .or_else(|| (nm_state.devices.len() == 1).then(|| nm_state.devices.first())?);

            view = match active_device {
                Some(device) => view.push(page.connections_section(
                    spacing,
                    &section.descriptions[connect_txt],
                    &section.descriptions[connected_txt],
                    &section.descriptions[disconnect_txt],
                    &section.descriptions[remove_txt],
                    &section.descriptions[settings_txt],
                    &section.descriptions[mobile_conns_txt],
                    &section.descriptions[unplugged_txt],
                    device.known_connections.iter(),
                    Some(device),
                )),
                None if !page.saved_connections.is_empty() => view.push(page.connections_section(
                    spacing,
                    &section.descriptions[connect_txt],
                    &section.descriptions[connected_txt],
                    &section.descriptions[disconnect_txt],
                    &section.descriptions[remove_txt],
                    &section.descriptions[settings_txt],
                    &section.descriptions[mobile_conns_txt],
                    &section.descriptions[unplugged_txt],
                    page.saved_connections.iter(),
                    None,
                )),
                None => view,
            };

            let add_network = crate::widget::page_list_item(
                fl!("add-network", "profile"),
                fl!("mobile-broadband", "add-desc"),
                "",
                "list-add-symbolic",
                Message::AddNetwork,
            );

            view.push(add_network)
                .spacing(spacing.space_l)
                .apply(Element::from)
                .map(crate::pages::Message::Mobile)
        })
}

fn popup_button(message: Message, text: &str) -> Element<'_, Message> {
    let spacing = cosmic::theme::spacing();
    widget::text::body(text)
        .align_y(Alignment::Center)
        .apply(widget::button::custom)
        .padding([spacing.space_xxxs, spacing.space_xs])
        .width(Length::Fill)
        .class(cosmic::theme::Button::MenuItem)
        .on_press(message)
        .into()
}

fn update_devices(conn: nmrs::NetworkManager) -> Task<crate::app::Message> {
    cosmic::task::future(async move {
        let filter =
            |device_type| matches!(device_type, network_manager::devices::DeviceType::Modem);

        match network_manager::devices::list(&conn, filter).await {
            Ok(devices) => Message::UpdateDevices(devices),
            Err(why) => Message::Error(why.to_string()),
        }
    })
}

fn load_saved_connections(conn: nmrs::NetworkManager) -> Task<crate::app::Message> {
    cosmic::task::future(async move {
        match conn.list_saved_connections().await {
            Ok(saved) => {
                let connections = saved
                    .into_iter()
                    .filter(|connection| {
                        connection.connection_type == "gsm" || connection.connection_type == "cdma"
                    })
                    .map(|connection| KnownDeviceConnection {
                        id: connection.id,
                        uuid: Arc::from(connection.uuid.as_str()),
                    })
                    .collect();
                Message::SavedConnections(connections)
            }
            Err(why) => Message::Error(why.to_string()),
        }
    })
}
