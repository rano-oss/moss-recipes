// Copyright 2026 System76 <info@system76.com>
// SPDX-License-Identifier: GPL-3.0-only

//! Fingerprint enrollment UI for the current user (via fprintd / fprintd-rs).

use super::fingerprint_art::FingerprintArt;
use super::{Message as UserMessage, Page as UsersPage};
use cosmic::iced::{Alignment, Length, Subscription};
use cosmic::iced::widget::canvas;
use cosmic::widget::{self, icon, settings, text};
use cosmic::{Apply, Element, Task};
use futures::channel::mpsc::Sender;
use futures::SinkExt;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Closed,
    Manage,
    Enrolling,
}

#[derive(Clone, Debug)]
pub struct State {
    pub available: bool,
    /// True after at least one successful enrolled-finger list this session.
    pub listed_once: bool,
    pub enrolled: Vec<String>,
    pub busy: bool,
    pub status: Option<String>,
    pub login_enabled: bool,
    pub panel: Panel,
    pub enroll_finger: Option<String>,
    pub enroll_stage: u32,
    pub enroll_stages: u32,
    pub enroll_hint: String,
    enroll_task: Option<cosmic::iced::task::Handle>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            available: false,
            listed_once: false,
            enrolled: Vec::new(),
            busy: false,
            status: None,
            login_enabled: super::fprint_config::FprintConfig::load().login_enabled,
            panel: Panel::Closed,
            enroll_finger: None,
            enroll_stage: 0,
            enroll_stages: 0,
            enroll_hint: String::new(),
            enroll_task: None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    Refresh,
    /// `enrolled` is `None` when the device is unavailable or the list call failed — keep
    /// the previous gallery once we have successfully listed this session.
    Loaded {
        available: bool,
        enrolled: Option<Vec<String>>,
    },
    OpenManage,
    /// Back from Manage → Users, or from Enrolling → Manage.
    ClosePanel,
    SelectFinger(String),
    EnrollProgress {
        result: String,
        done: bool,
        stage: u32,
        stages: u32,
    },
    EnrollFinished(Result<(), String>),
    Delete(String),
    Deleted(Result<(), String>),
    SetLoginEnabled(bool),
}

impl From<Message> for UserMessage {
    fn from(message: Message) -> Self {
        UserMessage::Fingerprint(message)
    }
}

impl State {
    pub fn abort_enroll(&mut self) {
        if let Some(handle) = self.enroll_task.take() {
            handle.abort();
        }
        self.busy = false;
        self.enroll_finger = None;
        self.enroll_stage = 0;
        self.enroll_stages = 0;
        self.enroll_hint.clear();
    }
}

/// Single Fingerprints navigation row under Password for the signed-in user.
pub fn rows_for_user_list(_page: &UsersPage) -> Vec<Element<'_, UserMessage>> {
    vec![widget::mouse_area(settings::item_row(vec![
        text::body(fl!("fingerprints"))
            .width(Length::Fill)
            .into(),
        icon::from_name("go-next-symbolic").size(16).icon().into(),
    ]))
    .on_press(UserMessage::Fingerprint(Message::OpenManage))
    .into()]
}

/// Nested manage/enroll content (shown instead of the user list).
pub fn panel_view(page: &UsersPage) -> Element<'_, UserMessage> {
    match page.fingerprint.panel {
        Panel::Closed => widget::space().into(),
        Panel::Manage => manage_view(page),
        Panel::Enrolling => enrolling_view(page),
    }
}

pub fn is_panel_open(page: &UsersPage) -> bool {
    page.fingerprint.panel != Panel::Closed
}

pub fn header_title(page: &UsersPage) -> Option<&'static str> {
    match page.fingerprint.panel {
        Panel::Closed => None,
        Panel::Manage => Some("Fingerprints"),
        Panel::Enrolling => Some("Enroll fingerprint"),
    }
}

/// Parent label for the sub-page back header.
pub fn header_parent(page: &UsersPage) -> &'static str {
    match page.fingerprint.panel {
        Panel::Enrolling => "Fingerprints",
        _ => "Users",
    }
}

fn manage_view(page: &UsersPage) -> Element<'_, UserMessage> {
    let fp = &page.fingerprint;
    let spacing = cosmic::theme::spacing();

    let mut column = widget::list_column().add(settings::item_row(vec![
        widget::column::with_capacity(2)
            .push(text::body(fl!("fingerprints", "login")))
            .push(text::caption(fl!("fingerprints", "login-desc")))
            .width(Length::Fill)
            .into(),
        widget::toggler(fp.login_enabled)
            .on_toggle(|enabled| UserMessage::Fingerprint(Message::SetLoginEnabled(enabled)))
            .into(),
    ]));

    if !fp.available {
        column = column.add(text::caption(fl!("fingerprints", "unavailable")));
        return column.into();
    }

    if let Some(status) = &fp.status {
        column = column.add(text::caption(status.clone()));
    }

    if fp.busy {
        column = column.add(text::caption(fl!("fingerprints", "working")));
    }

    if fp.enrolled.is_empty() && !fp.busy {
        column = column.add(text::caption(fl!("fingerprints", "none")));
    }

    for finger in cosmic_settings_fprint_subscription::FINGERS {
        let enrolled = fp.enrolled.iter().any(|e| e == *finger);
        let finger_id = (*finger).to_string();
        let action: Element<'_, UserMessage> = if enrolled {
            widget::button::destructive(fl!("fingerprints", "remove"))
                .on_press(UserMessage::Fingerprint(Message::Delete(finger_id)))
                .into()
        } else {
            widget::button::standard(fl!("fingerprints", "add"))
                .on_press(UserMessage::Fingerprint(Message::SelectFinger(finger_id)))
                .into()
        };
        column = column.add(settings::item(finger_label(finger), action));
    }

    widget::column::with_capacity(1)
        .push(column)
        .spacing(spacing.space_m)
        .width(Length::Fill)
        .into()
}

fn enrolling_view(page: &UsersPage) -> Element<'_, UserMessage> {
    let fp = &page.fingerprint;
    let spacing = cosmic::theme::spacing();

    let finger_name = fp
        .enroll_finger
        .as_deref()
        .map(finger_label)
        .unwrap_or_else(|| fl!("fingerprints", "add"));

    let hint = if fp.enroll_hint.is_empty() {
        fl!("fingerprints", "enrolling")
    } else {
        fp.enroll_hint.clone()
    };

    let art = canvas(FingerprintArt {
        lit: fp.enroll_stage,
        total: fp.enroll_stages,
    })
    .width(Length::Fixed(220.0))
    .height(Length::Fixed(220.0));

    widget::column::with_capacity(5)
        .push(text::title4(finger_name))
        .push(
            widget::container(art)
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .padding([spacing.space_l, 0]),
        )
        .push(
            text::body(hint)
                .apply(widget::container)
                .width(Length::Fill)
                .align_x(Alignment::Center),
        )
        .push(
            widget::button::standard(fl!("cancel"))
                .on_press(UserMessage::Fingerprint(Message::ClosePanel))
                .apply(widget::container)
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .padding([spacing.space_m, 0, 0, 0]),
        )
        .spacing(spacing.space_s)
        .width(Length::Fill)
        .align_x(Alignment::Center)
        .into()
}

pub fn finger_label(finger: &str) -> String {
    match finger {
        "left-thumb" => "Left thumb".into(),
        "left-index-finger" => "Left index finger".into(),
        "left-middle-finger" => "Left middle finger".into(),
        "left-ring-finger" => "Left ring finger".into(),
        "left-little-finger" => "Left little finger".into(),
        "right-thumb" => "Right thumb".into(),
        "right-index-finger" => "Right index finger".into(),
        "right-middle-finger" => "Right middle finger".into(),
        "right-ring-finger" => "Right ring finger".into(),
        "right-little-finger" => "Right little finger".into(),
        other => other.replace('-', " "),
    }
}

fn current_username() -> String {
    std::env::var("USER").unwrap_or_default()
}

pub fn refresh() -> Task<UserMessage> {
    cosmic::task::future(async move {
        let Ok(conn) = cosmic_settings_fprint_subscription::system_connection().await else {
            return UserMessage::from(Message::Loaded {
                available: false,
                enrolled: None,
            });
        };

        let available = cosmic_settings_fprint_subscription::device_available(&conn).await;
        if !available {
            return UserMessage::from(Message::Loaded {
                available: false,
                enrolled: None,
            });
        }

        let username = current_username();
        match cosmic_settings_fprint_subscription::list_enrolled(&conn, &username).await {
            Ok(enrolled) => UserMessage::from(Message::Loaded {
                available: true,
                enrolled: Some(enrolled),
            }),
            Err(_) => UserMessage::from(Message::Loaded {
                available: true,
                enrolled: None,
            }),
        }
    })
}

pub fn subscription(_page: &UsersPage) -> Subscription<UserMessage> {
    Subscription::none()
}

pub fn update(page: &mut UsersPage, message: Message) -> Task<UserMessage> {
    match message {
        Message::Refresh => return refresh(),
        Message::Loaded {
            available,
            enrolled,
        } => {
            page.fingerprint.available = available;
            if let Some(enrolled) = enrolled {
                page.fingerprint.enrolled = enrolled;
                page.fingerprint.listed_once = true;
            } else if !available && !page.fingerprint.listed_once {
                page.fingerprint.enrolled.clear();
            }
            if page.fingerprint.panel != Panel::Enrolling {
                page.fingerprint.busy = false;
            }
        }
        Message::OpenManage => {
            page.fingerprint.status = None;
            page.fingerprint.panel = Panel::Manage;
            return refresh();
        }
        Message::ClosePanel => {
            match page.fingerprint.panel {
                Panel::Enrolling => {
                    page.fingerprint.abort_enroll();
                    page.fingerprint.panel = Panel::Manage;
                    return refresh();
                }
                Panel::Manage | Panel::Closed => {
                    page.fingerprint.abort_enroll();
                    page.fingerprint.panel = Panel::Closed;
                    return refresh();
                }
            }
        }
        Message::SelectFinger(finger) => {
            page.fingerprint.abort_enroll();
            page.fingerprint.panel = Panel::Enrolling;
            page.fingerprint.enroll_finger = Some(finger.clone());
            page.fingerprint.enroll_stage = 0;
            page.fingerprint.enroll_stages = 0;
            page.fingerprint.enroll_hint = fl!("fingerprints", "enrolling");
            page.fingerprint.busy = true;

            let (task, handle) = cosmic::task::stream(cosmic::iced::stream::channel(
                16,
                move |mut output: Sender<UserMessage>| async move {
                    let Ok(conn) =
                        cosmic_settings_fprint_subscription::system_connection().await
                    else {
                        let _ = output
                            .send(UserMessage::from(Message::EnrollFinished(Err(
                                "D-Bus unavailable".into(),
                            ))))
                            .await;
                        return;
                    };
                    let username = current_username();
                    let (ptx, mut prx) = tokio::sync::mpsc::unbounded_channel::<
                        cosmic_settings_fprint_subscription::EnrollProgress,
                    >();
                    let enroll = tokio::spawn(async move {
                        cosmic_settings_fprint_subscription::enroll_finger(
                            &conn,
                            &username,
                            &finger,
                            move |progress| {
                                let _ = ptx.send(progress);
                            },
                        )
                        .await
                    });
                    let _abort = AbortOnDrop(enroll.abort_handle());

                    while let Some(progress) = prx.recv().await {
                        let done = progress.done;
                        let _ = output
                            .send(UserMessage::from(Message::EnrollProgress {
                                result: progress.result,
                                done: progress.done,
                                stage: progress.stage,
                                stages: progress.stages,
                            }))
                            .await;
                        if done {
                            break;
                        }
                    }

                    let result = match enroll.await {
                        Ok(Ok(())) => Ok(()),
                        Ok(Err(e)) => Err(e.to_string()),
                        Err(e) => Err(e.to_string()),
                    };
                    let _ = output
                        .send(UserMessage::from(Message::EnrollFinished(result)))
                        .await;
                },
            ))
            .abortable();
            page.fingerprint.enroll_task = Some(handle);
            return task;
        }
        Message::EnrollProgress {
            result,
            done: _,
            stage,
            stages,
        } => {
            page.fingerprint.enroll_stage = stage;
            if stages > 0 {
                page.fingerprint.enroll_stages = stages;
            }
            page.fingerprint.enroll_hint =
                cosmic_settings_fprint_subscription::enroll_status_hint(&result, false).into();
        }
        Message::EnrollFinished(result) => {
            page.fingerprint.enroll_task = None;
            page.fingerprint.busy = false;
            match result {
                Ok(()) => {
                    page.fingerprint.status = Some(fl!("fingerprints", "enroll-complete"));
                    page.fingerprint.panel = Panel::Manage;
                    page.fingerprint.enroll_finger = None;
                    page.fingerprint.enroll_hint.clear();
                }
                Err(why) => {
                    tracing::error!(%why, "fingerprint enroll failed");
                    page.fingerprint.enroll_hint = fl!("fingerprints", "enroll-failed");
                    page.fingerprint.status = Some(format!(
                        "{} ({why})",
                        fl!("fingerprints", "enroll-failed")
                    ));
                    page.fingerprint.panel = Panel::Manage;
                    page.fingerprint.enroll_finger = None;
                    page.fingerprint.enroll_stage = 0;
                    page.fingerprint.enroll_stages = 0;
                }
            }
            return refresh();
        }
        Message::Delete(finger) => {
            page.fingerprint.busy = true;
            page.fingerprint.status = Some(fl!("fingerprints", "working"));
            return cosmic::task::future(async move {
                let Ok(conn) = cosmic_settings_fprint_subscription::system_connection().await else {
                    return UserMessage::from(Message::Deleted(Err("D-Bus unavailable".into())));
                };
                let username = current_username();
                match cosmic_settings_fprint_subscription::delete_finger(&conn, &username, &finger)
                    .await
                {
                    Ok(()) => UserMessage::from(Message::Deleted(Ok(()))),
                    Err(e) => UserMessage::from(Message::Deleted(Err(e.to_string()))),
                }
            });
        }
        Message::Deleted(result) => {
            page.fingerprint.busy = false;
            match result {
                Ok(()) => page.fingerprint.status = None,
                Err(why) => {
                    tracing::error!(%why, "fingerprint delete failed");
                    page.fingerprint.status = Some(format!(
                        "{} ({why})",
                        fl!("fingerprints", "remove-failed")
                    ));
                }
            }
            return refresh();
        }
        Message::SetLoginEnabled(enabled) => {
            page.fingerprint.login_enabled =
                super::fprint_config::FprintConfig::write_login_enabled(enabled).login_enabled;
        }
    }

    Task::none()
}

struct AbortOnDrop(tokio::task::AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}
