// Copyright 2026 System76 <info@system76.com>
//! Native NetworkManager connection editor for COSMIC Settings.
//!
//! Create and edit profiles without launching `nm-connection-editor`.
//! Edits go through [`nmrs::SettingsPatch`] so unedited keys survive NM's
//! full-dictionary `Update`.

mod convert;
mod form;
mod view;

pub use convert::{
    ValidationError, apply_wireguard_secrets, build_create_settings, build_settings_patch,
    enrich_from_raw_settings, enterprise_key_password_from_secrets,
    enterprise_password_from_secrets, openvpn_key_password_from_secrets, validate_form,
    vpn_password_from_secrets, wifi_psk_from_secrets,
};
pub use form::{
    BrowseTarget, ConnectionKind, EditorForm, EditorMode, EditorPanel, EnterpriseForm,
    EthernetForm, IpFamilyForm, IpMethodChoice, MobileForm, OpenVpnForm, ProxyForm, VpnForm,
    WgPeerForm, WifiForm, WifiSecurityChoice,
};
pub use view::{
    Action as EditorAction, EditorMessage, IpMessage, OvpnMessage, WgPeerField, apply_message,
    view as view_editor,
};

use cosmic::dialog::file_chooser::{self, FileFilter};
use cosmic::{Element, Task};
use nmrs::SavedConnection;

/// Loads an existing profile into the editor form.
pub fn form_from_saved(saved: &SavedConnection) -> Result<EditorForm, String> {
    convert::form_from_saved(saved)
}

/// Loads a profile, its raw settings, and the secrets NetworkManager can return
/// (Wi-Fi key, 802.1X and VPN passwords). The baseline is refreshed afterwards
/// so loaded secrets are not treated as edits.
pub async fn form_from_saved_uuid(
    nm: &nmrs::NetworkManager,
    uuid: &str,
) -> Result<EditorForm, String> {
    let saved = nm
        .get_saved_connection(uuid)
        .await
        .map_err(|err| err.to_string())?;
    let mut form = form_from_saved(&saved)?;

    if let Ok(raw) = nm.get_saved_connection_raw(uuid).await {
        enrich_from_raw_settings(&mut form, &raw);
    }

    if let Some(security) = form.wifi.as_ref().map(|wifi| wifi.security)
        && security.requires_psk()
    {
        let mut password = nm
            .get_saved_connection_secrets(uuid, "802-11-wireless-security")
            .await
            .ok()
            .and_then(|secrets| wifi_psk_from_secrets(&secrets));

        if password.as_ref().is_none_or(String::is_empty) {
            let name = if security == WifiSecurityChoice::Wep {
                "wep-key0"
            } else {
                "psk"
            };
            password = agent_owned_secret(uuid, "802-11-wireless-security", name).await;
        }

        if let (Some(password), Some(wifi)) = (password.filter(|p| !p.is_empty()), form.wifi.as_mut())
        {
            wifi.password = password;
        }
    }

    let wifi_enterprise = form
        .wifi
        .as_ref()
        .is_some_and(|wifi| wifi.security.is_enterprise());
    if form
        .enterprise
        .as_ref()
        .is_some_and(|enterprise| enterprise.enabled || wifi_enterprise)
    {
        let secrets = nm.get_saved_connection_secrets(uuid, "802-1x").await.ok();
        let mut password = secrets
            .as_ref()
            .and_then(enterprise_password_from_secrets);
        if password.as_ref().is_none_or(String::is_empty) {
            password = agent_owned_secret(uuid, "802-1x", "password").await;
        }
        let key_password = secrets
            .as_ref()
            .and_then(enterprise_key_password_from_secrets);

        if let Some(enterprise) = form.enterprise.as_mut() {
            if let Some(password) = password.filter(|p| !p.is_empty()) {
                enterprise.password = password;
            }
            if let Some(password) = key_password.filter(|p| !p.is_empty()) {
                enterprise.private_key_password = password;
            }
        }
    }

    if form
        .vpn
        .as_ref()
        .is_some_and(|vpn| vpn.service_type != "wireguard")
        && let Ok(secrets) = nm.get_saved_connection_secrets(uuid, "vpn").await
        && let Some(vpn) = form.vpn.as_mut()
    {
        if let Some(password) = vpn_password_from_secrets(&secrets).filter(|p| !p.is_empty()) {
            vpn.password = password;
        }
        if let Some(password) =
            openvpn_key_password_from_secrets(&secrets).filter(|p| !p.is_empty())
        {
            vpn.ovpn.key_password = password;
        }
    }

    if form
        .vpn
        .as_ref()
        .is_some_and(|vpn| vpn.service_type == "wireguard")
        && let Ok(secrets) = nm.get_saved_connection_secrets(uuid, "wireguard").await
        && let Some(vpn) = form.vpn.as_mut()
    {
        apply_wireguard_secrets(vpn, &secrets);
    }

    form.baseline = Some(form.baseline_from_self());
    Ok(form)
}

/// Opens a certificate/key chooser and answers with [`EditorMessage::FilePicked`].
/// Cancelling the dialog produces no message.
pub fn browse_file_task(target: BrowseTarget) -> Task<EditorMessage> {
    let title = fl!("connection-editor", "browse-title");
    let accept = fl!("connection-editor", "browse-select");
    let filter_certs = fl!("connection-editor", "browse-filter-certs");
    let filter_all = fl!("connection-editor", "browse-filter-all");

    Task::future(async move {
        file_chooser::open::Dialog::new()
            .title(title)
            .accept_label(accept)
            .modal(false)
            .filter(
                FileFilter::new(&filter_certs)
                    .glob("*.pem")
                    .glob("*.crt")
                    .glob("*.key")
                    .glob("*.p12")
                    .glob("*.pkcs12"),
            )
            .filter(FileFilter::new(&filter_all).glob("*"))
            .open_file()
            .await
            .ok()
            .and_then(|response| response.url().to_file_path().ok())
            .map(|path| EditorMessage::FilePicked {
                target,
                path: path.to_string_lossy().into_owned(),
            })
    })
    .then(|message| match message {
        Some(message) => Task::done(message),
        None => Task::none(),
    })
}

/// Empty create form for the given connection kind.
pub fn form_for_create(kind: ConnectionKind) -> EditorForm {
    EditorForm::create(kind)
}

/// Fallback for agent-owned secrets stored by COSMIC Settings' secret agent.
async fn agent_owned_secret(uuid: &str, setting_name: &str, secret_name: &str) -> Option<String> {
    const SECRET_ID: &str = "com.system76.CosmicSettings.NetworkManager";

    let ss = secret_service::SecretService::connect(secret_service::EncryptionType::Dh)
        .await
        .ok()?;
    let collection = ss.get_default_collection().await.ok()?;
    let mut attributes = std::collections::HashMap::new();
    attributes.insert("application", SECRET_ID);
    attributes.insert("uuid", uuid);
    attributes.insert("setting_name", setting_name);

    let items = collection.search_items(attributes).await.ok()?;
    for item in items {
        let attrs = item.get_attributes().await.ok()?;
        if attrs.get("name").map(String::as_str) != Some(secret_name) {
            continue;
        }
        let secret = item.get_secret().await.ok()?;
        return String::from_utf8(secret).ok();
    }
    None
}

/// Renders the scrollable editor as full page content; map [`EditorMessage`] in the parent.
pub fn page_content<'a, Message: Clone + 'a>(
    form: &'a EditorForm,
    map: impl Fn(EditorMessage) -> Message + Copy + 'a,
) -> Element<'a, Message> {
    view_editor(form).map(map)
}

