// If the way this handles surface/window is awkward, could inform design of multi-window in iced

#![allow(clippy::single_match)]

use crate::fingerprint_art::{FingerprintArt, VerifyLook};
use crate::fl;
use crate::fprint;
use crate::subscriptions::polkit_agent::PolkitError;
use crate::subscriptions::polkit_agent_helper;
use cosmic::iced::event::{PlatformSpecific, wayland};
use cosmic::iced::platform_specific::shell::commands::layer_surface::{
    KeyboardInteractivity, Layer, destroy_layer_surface,
};
use cosmic::iced::runtime::platform_specific::wayland::layer_surface::SctkLayerSurfaceSettings;
use cosmic::iced::widget::canvas;
use cosmic::iced::window::Id as SurfaceId;
use cosmic::iced::{self, Length, Subscription, Task};
use cosmic::surface::action::{LiveSettings, simple_layer_shell};
use cosmic::{Element, widget};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use tokio::sync::oneshot;

pub static POLKIT_DIALOG_ID: LazyLock<widget::Id> =
    LazyLock::new(|| widget::Id::new("polkit-dialog".to_string()));

#[derive(Clone, Debug)]
pub struct Params {
    pub pw_name: String,
    pub action_id: String,
    pub message: String,
    pub icon_name: Option<String>,
    pub details: HashMap<String, String>,
    pub cookie: String,
    // XXX `Clone` bound is awkward here
    pub response_sender: Arc<Mutex<Option<oneshot::Sender<Result<(), PolkitError>>>>>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Agent(polkit_agent_helper::Event),
    Authenticate,
    Cancel,
    Layer(wayland::LayerEvent, SurfaceId),
    Password(String),
    Sent(bool),
    TogglePasswordVisibility,
    Fprint(fprint::Event),
}

pub struct State {
    id: SurfaceId,
    pub params: Params,
    responder: Option<polkit_agent_helper::Responder>,
    password: String,
    password_visible: bool,
    message: Option<String>,
    password_label: String,
    echo: bool,
    pub text_input_id: iced::id::Id,
    sensitive: bool,
    retries: u32,
    msg_cancel: String,
    msg_authenticate: String,
    msg_authentication_required: String,
    msg_invalid_password: String,
    /// When set, polkit-agent-helper PAM subscription is active.
    auth_round: Option<u64>,
    next_auth_round: u64,
    /// Password to send once Responder arrives; empty string = ticket-only wait.
    pending_response: Option<String>,
    fprint_listening: bool,
    fprint_status: Option<String>,
    fprint_look: VerifyLook,
}

impl State {
    pub fn new<T: Send + Sync + 'static>(
        id: SurfaceId,
        params: Params,
    ) -> (Self, Task<cosmic::Action<T>>) {
        let text_input_id = iced::id::Id::unique();
        let cmd = cosmic::surface::surface_task(simple_layer_shell(
            || LiveSettings::default(),
            move || SctkLayerSurfaceSettings {
                id,
                keyboard_interactivity: KeyboardInteractivity::Exclusive,
                namespace: "osd".into(),
                layer: Layer::Overlay,
                size: None,
                ..Default::default()
            },
            None::<fn() -> Element<'static, cosmic::Action<T>>>,
        ));
        (
            Self {
                id,
                params,
                responder: None,
                password: String::new(),
                password_visible: false,
                message: None,
                password_label: String::new(),
                echo: false,
                text_input_id,
                sensitive: true,
                retries: 0,
                msg_cancel: fl!("cancel"),
                msg_authenticate: fl!("authenticate"),
                msg_authentication_required: fl!("authentication-required"),
                msg_invalid_password: fl!("invalid-password"),
                auth_round: None,
                next_auth_round: 1,
                pending_response: None,
                fprint_listening: fprint::fingerprint_enabled(),
                fprint_status: None,
                fprint_look: VerifyLook::Dim,
            },
            cmd,
        )
    }

    pub fn cancel<T>(self) -> Task<T> {
        fprint::clear_session_ticket();
        self.respond(Err(PolkitError::Cancelled))
    }

    /// Close the dialog after polkit CancelAuthentication (often post-SUCCESS).
    pub fn dismiss<T>(self) -> Task<T> {
        fprint::clear_session_ticket();
        self.respond(Ok(()))
    }

    fn respond<T>(self, res: Result<(), PolkitError>) -> Task<T> {
        fprint::clear_session_ticket();
        if let Some(sender) = self.params.response_sender.lock().unwrap().take() {
            let _ = sender.send(res);
        }
        destroy_layer_surface(self.id)
    }

    pub fn begin_auth(&mut self, response: String) {
        self.sensitive = false;
        self.responder = None;
        self.pending_response = Some(response);
        let round = self.next_auth_round;
        self.next_auth_round = self.next_auth_round.saturating_add(1);
        self.auth_round = Some(round);
    }

    pub fn update(mut self, event: Msg) -> (Option<Self>, Task<Msg>) {
        match event {
            Msg::Layer(layer_event, id) => match layer_event {
                wayland::LayerEvent::Focused => {
                    let cmd = widget::text_input::focus(self.text_input_id.clone());
                    return (Some(self), cmd);
                }
                wayland::LayerEvent::Done if id == self.id => return (None, self.cancel()),
                _ => {}
            },
            Msg::Agent(agent_msg) => match agent_msg {
                polkit_agent_helper::Event::Responder(responder) => {
                    if let Some(response) = self.pending_response.take() {
                        // Password path: send typed password. Ticket path: empty string
                        // — pam_exec should admit before a prompt; if a prompt still
                        // arrives, Request handling below re-enables the field.
                        if !response.is_empty() {
                            let responder2 = responder.clone();
                            self.responder = Some(responder);
                            return (
                                Some(self),
                                Task::perform(
                                    async move { responder2.response(&response).await },
                                    |result| Msg::Sent(result.is_ok()),
                                ),
                            );
                        }
                    }
                    self.responder = Some(responder);
                }
                polkit_agent_helper::Event::Failed => {
                    return (None, self.respond(Err(PolkitError::Failed)));
                }
                polkit_agent_helper::Event::Request(s, echo) => {
                    self.password_label = s;
                    self.echo = echo;
                    if !self.sensitive {
                        self.retries += 1;
                        self.sensitive = true;
                        self.password.clear();
                        let cmd = widget::text_input::focus(self.text_input_id.clone());
                        return (Some(self), cmd);
                    }
                }
                polkit_agent_helper::Event::ShowError(s) => {
                    self.message = Some(s);
                }
                polkit_agent_helper::Event::ShowDebug(s) => {
                    self.message = Some(s);
                }
                polkit_agent_helper::Event::Complete(success) => {
                    if success {
                        return (None, self.respond(Ok(())));
                    } else {
                        self.retries += 1;
                        self.sensitive = true;
                        self.responder = None;
                        self.auth_round = None;
                        self.pending_response = None;
                        self.password.clear();
                        self.fprint_listening = true;
                        self.fprint_look = VerifyLook::Dim;
                        let cmd = widget::text_input::focus(self.text_input_id.clone());
                        return (Some(self), cmd);
                    };
                }
            },
            Msg::Authenticate => {
                if self.auth_round.is_some() {
                    return (Some(self), Task::none());
                }
                self.fprint_listening = false;
                let password = self.password.clone();
                self.begin_auth(password);
            }
            Msg::Cancel => return (None, self.cancel()),
            Msg::Password(password) => {
                self.password = password;
            }
            Msg::TogglePasswordVisibility => {
                self.password_visible = !self.password_visible;
            }
            Msg::Sent(success) => {
                if !success {
                    self.sensitive = true;
                    self.password.clear();
                    self.auth_round = None;
                    self.pending_response = None;
                    self.fprint_listening = true;
                    log::error!("failed to send password");
                }
            }
            Msg::Fprint(ev) => match ev {
                fprint::Event::Status(s) => {
                    self.fprint_status = Some(s);
                    if self.fprint_look != VerifyLook::Matched {
                        self.fprint_look = VerifyLook::Waiting;
                    }
                }
                fprint::Event::Matched => {
                    self.fprint_listening = false;
                    self.fprint_look = VerifyLook::Matched;
                    self.fprint_status = Some(fl!("fingerprint-matched"));
                    if let Err(err) = fprint::write_session_ticket() {
                        log::error!("failed to write fingerprint ticket: {err}");
                    }
                    // Kick polkit-agent-helper so pam_exec admits the fresh ticket
                    // (BeginAuthentication Ok alone is not enough for authorization).
                    if self.auth_round.is_none() {
                        self.begin_auth(String::new());
                    }
                    return (Some(self), Task::none());
                }
                fprint::Event::Unavailable(s) => {
                    self.fprint_listening = false;
                    self.fprint_look = VerifyLook::Dim;
                    self.fprint_status = Some(s);
                }
                fprint::Event::Failed(s) => {
                    self.fprint_look = VerifyLook::Dim;
                    self.fprint_status = Some(s);
                    // Keep listening unless verify task exited; Failed often ends the task.
                    self.fprint_listening = false;
                }
            },
        }
        (Some(self), Task::none())
    }

    pub fn view(&self) -> cosmic::Element<'_, Msg> {
        let placeholder = if self.password_label.is_empty() {
            fl!("password")
        } else {
            self.password_label.trim_end_matches(':').to_string()
        };
        let mut password_input = if !self.echo {
            widget::secure_input(
                placeholder,
                &self.password,
                Some(Msg::TogglePasswordVisibility),
                !self.password_visible,
            )
            .id(self.text_input_id.clone())
        } else {
            widget::text_input(placeholder, &self.password).id(self.text_input_id.clone())
        };
        let cancel_button = widget::button::standard(&self.msg_cancel).on_press(Msg::Cancel);
        let mut authenticate_button = widget::button::suggested(&self.msg_authenticate);
        if self.sensitive {
            password_input = password_input.on_input(Msg::Password);
            password_input = password_input.on_submit(|_| Msg::Authenticate);
            authenticate_button = authenticate_button.on_press(Msg::Authenticate);
        }

        let show_fingerprint = self.fprint_listening
            || self.fprint_status.is_some()
            || self.fprint_look != VerifyLook::Dim;

        let mut right_column: Vec<cosmic::Element<_>> = Vec::new();
        if show_fingerprint {
            let art = canvas(FingerprintArt {
                look: self.fprint_look,
            })
            .width(Length::Fixed(120.0))
            .height(Length::Fixed(120.0));
            right_column.push(widget::container(art).center_x(Length::Fill).into());
        }
        right_column.push(password_input.into());

        if let Some(status) = self.fprint_status.as_deref().or(self.message.as_deref()) {
            // Hide the settings-disabled notice; password field is enough.
            if status != "fingerprint disabled in settings" {
                right_column.push(widget::text::body(status).into());
            }
        } else if self.retries > 0 {
            right_column.push(
                widget::text::body(&self.msg_invalid_password)
                    .class(cosmic::theme::Text::Color(iced::Color::from_rgb(
                        1.0, 0.0, 0.0,
                    )))
                    .into(),
            );
        } else if show_fingerprint {
            right_column.push(widget::text::body(fl!("fingerprint-or-password")).into());
        }

        let icon = widget::icon::from_name(
            self.params
                .icon_name
                .as_deref()
                .unwrap_or("dialog-authentication"),
        )
        .size(64);
        widget::autosize::autosize(
            widget::dialog::dialog()
                .title(&self.msg_authentication_required)
                .body(&self.params.message)
                .control(widget::column::with_children(right_column).spacing(8))
                .icon(icon)
                .primary_action(authenticate_button)
                .secondary_action(cancel_button),
            POLKIT_DIALOG_ID.clone(),
        )
        .min_width(1.)
        .min_height(1.)
        .into()
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        let mut subs = vec![iced::event::listen_with(|e, _status, _id| match e {
            iced::Event::PlatformSpecific(PlatformSpecific::Wayland(wayland::Event::Layer(
                e,
                _,
                id,
            ))) => Some(Msg::Layer(e, id)),
            _ => None,
        })];

        if let Some(round) = self.auth_round {
            subs.push(
                polkit_agent_helper::subscription(
                    &self.params.pw_name,
                    &self.params.cookie,
                    round,
                )
                .map(Msg::Agent),
            );
        }

        if self.fprint_listening {
            subs.push(fprint::subscription(&self.params.pw_name).map(Msg::Fprint));
        }

        Subscription::batch(subs)
    }
}
