// Copyright 2026 System76 <info@system76.com>

use std::borrow::Cow;

use cosmic::iced::{Alignment, Length};
use cosmic::widget::{self, column, settings};
use cosmic::{Apply, Element};

use super::form::{
    AddrGenModeChoice, BrowseTarget, ConnectionKind, DnsOverTlsChoice, DuplexChoice,
    EapMethodChoice, EditorForm, EditorPanel, EnterpriseForm, EthernetForm, Ip6PrivacyChoice,
    IpFamilyForm, IpMethodChoice, LldpChoice, MacRandomizationChoice, MeteredChoice, MobileForm,
    OvpnConnectionType, OvpnProxyType, Phase2Choice, PowersaveChoice, ProxyForm,
    ProxyMethodChoice, ResolveModeChoice, VpnForm, WgPeerForm, WifiBandChoice, WifiForm,
    WifiModeChoice, WifiSecurityChoice,
};

/// Edits to one IP family; wrapped in [`EditorMessage::Ipv4`] / [`EditorMessage::Ipv6`].
#[derive(Clone, Debug)]
pub enum IpMessage {
    Method(usize),
    /// `(line index, text)`; an index past the end appends a line.
    Address(usize, String),
    Gateway(String),
    Dns(String),
    DnsSearch(String),
    Route(usize, String),
    NeverDefault(bool),
    IgnoreAutoDns(bool),
    IgnoreAutoRoutes(bool),
    /// The family must configure successfully (inverse of `may-fail`).
    Required(bool),
    RouteMetric(String),
    DhcpHostname(String),
    DhcpSendHostname(bool),
    DhcpTimeout(String),
    /// IPv4 only.
    DhcpClientId(String),
    /// IPv6 only.
    DhcpDuid(String),
    /// IPv6 only.
    Ip6Privacy(usize),
    /// IPv6 only.
    AddrGenMode(usize),
}

/// Edits to the typed OpenVPN options; wrapped in [`EditorMessage::Ovpn`].
#[derive(Clone, Debug)]
pub enum OvpnMessage {
    ConnectionType(usize),
    ProtoTcp(bool),
    Cipher(String),
    Auth(String),
    TunnelMtu(String),
    Ca(String),
    Cert(String),
    Key(String),
    KeyPassword(String),
    ToggleKeyPasswordVisibility,
    TlsAuth(String),
    TaDir(String),
    TlsCrypt(String),
    TlsCryptV2(String),
    Compress(String),
    ProxyType(usize),
    ProxyServer(String),
    ProxyPort(String),
    HttpProxyUsername(String),
}

/// Column in a WireGuard peer row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WgPeerField {
    PublicKey,
    Endpoint,
    AllowedIps,
    PresharedKey,
    Keepalive,
}

#[derive(Clone, Debug)]
pub enum EditorMessage {
    // Navigation
    OpenPanel(EditorPanel),
    ClosePanel,
    // General
    Name(String),
    Autoconnect(bool),
    AutoconnectPriority(String),
    InterfaceName(String),
    AllUsers(bool),
    Metered(usize),
    Zone(String),
    Secondaries(String),
    Mdns(usize),
    Llmnr(usize),
    DnsOverTls(usize),
    Lldp(usize),
    // Wi-Fi
    Ssid(String),
    Security(usize),
    Password(String),
    TogglePasswordVisibility,
    Hidden(bool),
    Bssid(String),
    WifiMode(usize),
    WifiBand(usize),
    WifiChannel(String),
    WifiMac(String),
    WifiClonedMac(String),
    WifiMacRandomization(usize),
    WifiMtu(String),
    WifiPowersave(usize),
    WifiWakeOnWlan(String),
    // Ethernet
    EthMac(String),
    EthClonedMac(String),
    EthMtu(String),
    EthAutoNegotiate(bool),
    EthSpeed(String),
    EthDuplex(usize),
    EthWakeOnLan(String),
    // Mobile
    MobileApn(String),
    MobileNumber(String),
    MobileUsername(String),
    MobilePassword(String),
    MobileTogglePasswordVisibility,
    /// `0` = GSM, `1` = CDMA.
    MobileType(usize),
    // 802.1X
    EapEnabled(bool),
    EapMethod(usize),
    EapPhase2(usize),
    EapIdentity(String),
    EapAnonymousIdentity(String),
    EapPassword(String),
    EapTogglePasswordVisibility,
    EapDomainSuffixMatch(String),
    EapCaCert(String),
    EapSystemCaCerts(bool),
    EapClientCert(String),
    EapPrivateKey(String),
    EapPrivateKeyPassword(String),
    EapToggleKeyPasswordVisibility,
    // VPN
    VpnUserName(String),
    VpnPassword(String),
    VpnTogglePasswordVisibility,
    VpnGateway(String),
    VpnPersistent(bool),
    /// `(line index, text)` of the extra `key=value` entries.
    VpnDataLine(usize, String),
    VpnWgListenPort(String),
    VpnWgMtu(String),
    VpnWgFwmark(String),
    VpnWgPrivateKey(String),
    VpnWgTogglePrivateKeyVisibility,
    VpnWgPeerRoutes(bool),
    /// `(peer index, field, text)`; an index past the end appends a peer.
    VpnWgPeer(usize, WgPeerField, String),
    Ovpn(OvpnMessage),
    // File picker
    Browse(BrowseTarget),
    FilePicked {
        target: BrowseTarget,
        path: String,
    },
    // Proxy
    ProxyMethod(usize),
    ProxyBrowserOnly(bool),
    ProxyPacUrl(String),
    ProxyPacScript(String),
    // IP
    Ipv4(IpMessage),
    Ipv6(IpMessage),
    Save,
    Cancel,
}

pub fn view(form: &EditorForm) -> Element<'_, EditorMessage> {
    match form.panel {
        EditorPanel::Main => main_view(form),
        EditorPanel::Hardware => hardware_view(form),
        EditorPanel::IpAdvanced => ip_advanced_view(form),
        EditorPanel::Security => security_view(form),
        EditorPanel::ProxySharing => proxy_section(&form.proxy),
    }
}

fn main_view(form: &EditorForm) -> Element<'_, EditorMessage> {
    let spacing = cosmic::theme::spacing();
    let mut sections = column::with_capacity(8).spacing(spacing.space_m);

    sections = sections.push(general_essentials(form));

    if let Some(wifi) = &form.wifi {
        sections = sections.push(wifi_essentials(wifi));
    }
    if let Some(mobile) = &form.mobile {
        sections = sections.push(mobile_essentials(mobile));
    }
    if let Some(vpn) = &form.vpn {
        sections = sections.push(vpn_essentials(vpn));
    }

    sections = sections
        .push(ip_method_section(
            fl!("connection-editor", "ipv4"),
            &form.ipv4,
            true,
        ))
        .push(ip_method_section(
            fl!("connection-editor", "ipv6"),
            &form.ipv6,
            false,
        ))
        .push(advanced_nav(form));

    if let Some(error) = &form.error {
        sections = sections.push(widget::text::body(error.clone()).width(Length::Fill));
    }

    sections.push(footer_actions(form)).spacing(spacing.space_l).into()
}

fn hardware_view(form: &EditorForm) -> Element<'_, EditorMessage> {
    let spacing = cosmic::theme::spacing();
    let mut sections = column::with_capacity(3).spacing(spacing.space_m);

    sections = sections.push(
        settings::section()
            .title(fl!("connection-editor", "advanced-hardware"))
            .add(text_row(
                fl!("connection-editor", "interface-name"),
                String::new(),
                &form.interface_name,
                EditorMessage::InterfaceName,
            )),
    );

    if let Some(wifi) = &form.wifi {
        sections = sections.push(wifi_hardware(wifi));
    }
    if let Some(ethernet) = &form.ethernet {
        sections = sections.push(ethernet_section(ethernet));
    }
    if let Some(mobile) = &form.mobile {
        sections = sections.push(mobile_hardware(mobile));
    }
    if let Some(vpn) = form
        .vpn
        .as_ref()
        .filter(|vpn| vpn.service_type == "wireguard")
    {
        sections = sections.push(wireguard_hardware(vpn));
    }

    sections.into()
}

fn ip_advanced_view(form: &EditorForm) -> Element<'_, EditorMessage> {
    let spacing = cosmic::theme::spacing();
    column::with_capacity(3)
        .spacing(spacing.space_m)
        .push(connection_advanced(form))
        .push(ip_section(
            fl!("connection-editor", "ipv4"),
            &form.ipv4,
            true,
        ))
        .push(ip_section(
            fl!("connection-editor", "ipv6"),
            &form.ipv6,
            false,
        ))
        .into()
}

fn security_view(form: &EditorForm) -> Element<'_, EditorMessage> {
    let spacing = cosmic::theme::spacing();
    let mut sections = column::with_capacity(2).spacing(spacing.space_m);

    if let Some(enterprise) = &form.enterprise {
        let wifi_enterprise = form
            .wifi
            .as_ref()
            .is_some_and(|wifi| wifi.security.is_enterprise());
        let wired = form.kind == ConnectionKind::Wired;
        if enterprise.enabled || wifi_enterprise || wired {
            sections = sections.push(enterprise_section(form.kind, enterprise));
        }
    }

    if let Some(vpn) = &form.vpn {
        sections = sections.push(vpn_section(vpn));
    }

    sections.into()
}

fn footer_actions(form: &EditorForm) -> Element<'_, EditorMessage> {
    let spacing = cosmic::theme::spacing();
    let save = if form.saving {
        widget::button::suggested(fl!("save"))
    } else {
        widget::button::suggested(fl!("save")).on_press(EditorMessage::Save)
    };
    let cancel = widget::button::standard(fl!("cancel")).on_press(EditorMessage::Cancel);

    widget::row::with_capacity(2)
        .spacing(spacing.space_s)
        .push(cancel)
        .push(save)
        .apply(widget::container)
        .width(Length::Fill)
        .align_x(Alignment::End)
        .into()
}

fn show_security_nav(form: &EditorForm) -> bool {
    match form.kind {
        ConnectionKind::Wifi => form
            .wifi
            .as_ref()
            .is_some_and(|wifi| wifi.security.is_enterprise()),
        ConnectionKind::Wired | ConnectionKind::Vpn => true,
        ConnectionKind::Mobile => false,
    }
}

fn panel_nav_item(
    label: String,
    message: EditorMessage,
) -> widget::list::ListButton<'static, EditorMessage> {
    settings::item_row(vec![
        widget::text::body(label)
            .width(Length::Fill)
            .into(),
        widget::icon::from_name("go-next-symbolic")
            .size(16)
            .icon()
            .into(),
    ])
    .apply(widget::list::button)
    .on_press(message)
}

fn advanced_nav(form: &EditorForm) -> Element<'_, EditorMessage> {
    let mut section = settings::section()
        .add(panel_nav_item(
            fl!("connection-editor", "advanced-hardware"),
            EditorMessage::OpenPanel(EditorPanel::Hardware),
        ))
        .add(panel_nav_item(
            fl!("connection-editor", "advanced-ip"),
            EditorMessage::OpenPanel(EditorPanel::IpAdvanced),
        ));

    if show_security_nav(form) {
        section = section.add(panel_nav_item(
            fl!("connection-editor", "advanced-security"),
            EditorMessage::OpenPanel(EditorPanel::Security),
        ));
    }

    section
        .add(panel_nav_item(
            fl!("connection-editor", "advanced-proxy"),
            EditorMessage::OpenPanel(EditorPanel::ProxySharing),
        ))
        .into()
}

// ---------------------------------------------------------------------------
// Row helpers
// ---------------------------------------------------------------------------

fn text_row<'a>(
    label: String,
    placeholder: String,
    value: impl Into<Cow<'a, str>>,
    on_input: impl Fn(String) -> EditorMessage + 'a,
) -> Element<'a, EditorMessage> {
    settings::item::builder(label)
        .control(
            widget::text_input(placeholder, value)
                .on_input(on_input)
                .width(Length::Fill),
        )
        .into()
}

/// Path input with a trailing Browse button that opens the file chooser.
fn browse_row<'a>(
    label: String,
    placeholder: String,
    value: &'a str,
    on_input: impl Fn(String) -> EditorMessage + 'a,
    target: BrowseTarget,
) -> Element<'a, EditorMessage> {
    let spacing = cosmic::theme::spacing();
    settings::item::builder(label)
        .control(
            widget::row::with_capacity(2)
                .spacing(spacing.space_xxs)
                .align_y(Alignment::Center)
                .push(
                    widget::text_input(placeholder, value)
                        .on_input(on_input)
                        .width(Length::Fill),
                )
                .push(
                    widget::button::standard(fl!("connection-editor", "browse"))
                        .on_press(EditorMessage::Browse(target)),
                ),
        )
        .into()
}

fn secret_row<'a>(
    label: String,
    value: &'a str,
    hidden: bool,
    toggle: EditorMessage,
    on_input: impl Fn(String) -> EditorMessage + 'a,
) -> Element<'a, EditorMessage> {
    settings::item::builder(label)
        .control(
            widget::text_input::secure_input("", value, Some(toggle), hidden)
                .on_input(on_input)
                .width(Length::Fill),
        )
        .into()
}

fn toggle_row<'a>(
    label: String,
    value: bool,
    on_toggle: impl Fn(bool) -> EditorMessage + 'static,
) -> widget::list::ListButton<'a, EditorMessage> {
    settings::item::builder(label).toggler(value, on_toggle)
}

fn dropdown_row<'a>(
    label: String,
    labels: Vec<String>,
    selected: Option<usize>,
    on_select: impl Fn(usize) -> EditorMessage + Send + Sync + 'static,
) -> Element<'a, EditorMessage> {
    settings::item::builder(label)
        .control(widget::dropdown(labels, selected, on_select))
        .into()
}

/// One text input per non-empty line plus a trailing blank row for adding.
fn lines_row<'a>(
    label: String,
    placeholder: String,
    text: &'a str,
    on_line: fn(usize, String) -> EditorMessage,
) -> Element<'a, EditorMessage> {
    let spacing = cosmic::theme::spacing();
    let lines = non_empty_lines(text);
    let mut rows = column::with_capacity(lines.len() + 1).spacing(spacing.space_xxs);

    for (index, line) in lines.iter().enumerate() {
        rows = rows.push(
            widget::text_input("", *line)
                .on_input(move |value| on_line(index, value))
                .width(Length::Fill),
        );
    }
    let next = lines.len();
    rows = rows.push(
        widget::text_input(placeholder, "")
            .on_input(move |value| on_line(next, value))
            .width(Length::Fill),
    );

    settings::item::builder(label).control(rows).into()
}

fn non_empty_lines(text: &str) -> Vec<&str> {
    text.split('\n').filter(|line| !line.is_empty()).collect()
}

fn set_line(text: &mut String, index: usize, value: String) {
    let mut lines: Vec<String> = non_empty_lines(text)
        .into_iter()
        .map(str::to_string)
        .collect();
    match lines.get_mut(index) {
        Some(line) => *line = value,
        None => lines.push(value),
    }
    lines.retain(|line| !line.is_empty());
    *text = lines.join("\n");
}

// ---------------------------------------------------------------------------
// Sections
// ---------------------------------------------------------------------------

fn general_essentials(form: &EditorForm) -> Element<'_, EditorMessage> {
    settings::section()
        .title(fl!("connection-editor", "general"))
        .add(text_row(
            fl!("connection-editor", "name"),
            String::new(),
            &form.name,
            EditorMessage::Name,
        ))
        .add(toggle_row(
            fl!("connection-editor", "autoconnect"),
            form.autoconnect,
            EditorMessage::Autoconnect,
        ))
        .into()
}

fn connection_advanced(form: &EditorForm) -> Element<'_, EditorMessage> {
    let metered_labels: Vec<String> = MeteredChoice::ALL
        .iter()
        .map(|choice| match choice {
            MeteredChoice::Unknown => fl!("connection-editor", "metered-unknown"),
            MeteredChoice::Yes => fl!("connection-editor", "metered-yes"),
            MeteredChoice::No => fl!("connection-editor", "metered-no"),
        })
        .collect();

    let resolve_labels = || -> Vec<String> {
        ResolveModeChoice::ALL
            .iter()
            .map(|choice| match choice {
                ResolveModeChoice::Default => fl!("connection-editor", "resolve-default"),
                ResolveModeChoice::No => fl!("connection-editor", "resolve-no"),
                ResolveModeChoice::Resolve => fl!("connection-editor", "resolve-resolve"),
                ResolveModeChoice::Report => fl!("connection-editor", "resolve-report"),
            })
            .collect()
    };
    let dot_labels: Vec<String> = DnsOverTlsChoice::ALL
        .iter()
        .map(|choice| match choice {
            DnsOverTlsChoice::Default => fl!("connection-editor", "resolve-default"),
            DnsOverTlsChoice::No => fl!("connection-editor", "resolve-no"),
            DnsOverTlsChoice::Opportunistic => fl!("connection-editor", "dot-opportunistic"),
            DnsOverTlsChoice::Yes => fl!("connection-editor", "dot-yes"),
        })
        .collect();
    let lldp_labels: Vec<String> = LldpChoice::ALL
        .iter()
        .map(|choice| match choice {
            LldpChoice::Default => fl!("connection-editor", "resolve-default"),
            LldpChoice::Disable => fl!("connection-editor", "lldp-disable"),
            LldpChoice::EnableRx => fl!("connection-editor", "lldp-enable-rx"),
        })
        .collect();

    settings::section()
        .title(fl!("connection-editor", "advanced-ip"))
        .add(text_row(
            fl!("connection-editor", "autoconnect-priority"),
            String::new(),
            form.autoconnect_priority.to_string(),
            EditorMessage::AutoconnectPriority,
        ))
        .add(toggle_row(
            fl!("connection-editor", "all-users"),
            form.all_users,
            EditorMessage::AllUsers,
        ))
        .add(dropdown_row(
            fl!("connection-editor", "metered"),
            metered_labels,
            form.metered.index(),
            EditorMessage::Metered,
        ))
        .add(text_row(
            fl!("connection-editor", "zone"),
            String::new(),
            &form.zone,
            EditorMessage::Zone,
        ))
        .add(text_row(
            fl!("connection-editor", "secondaries"),
            fl!("connection-editor", "secondaries-hint"),
            &form.secondaries,
            EditorMessage::Secondaries,
        ))
        .add(dropdown_row(
            fl!("connection-editor", "mdns"),
            resolve_labels(),
            form.mdns.index(),
            EditorMessage::Mdns,
        ))
        .add(dropdown_row(
            fl!("connection-editor", "llmnr"),
            resolve_labels(),
            form.llmnr.index(),
            EditorMessage::Llmnr,
        ))
        .add(dropdown_row(
            fl!("connection-editor", "dns-over-tls"),
            dot_labels,
            form.dns_over_tls.index(),
            EditorMessage::DnsOverTls,
        ))
        .add(dropdown_row(
            fl!("connection-editor", "lldp"),
            lldp_labels,
            form.lldp.index(),
            EditorMessage::Lldp,
        ))
        .into()
}

fn security_label(choice: WifiSecurityChoice) -> String {
    match choice {
        WifiSecurityChoice::Open => fl!("connection-editor", "security-open"),
        WifiSecurityChoice::Wep => fl!("connection-editor", "security-wep"),
        WifiSecurityChoice::WpaPsk => fl!("connection-editor", "security-wpa-psk"),
        WifiSecurityChoice::Sae => fl!("connection-editor", "security-sae"),
        WifiSecurityChoice::WpaEap => fl!("connection-editor", "security-wpa-eap"),
    }
}

fn wifi_essentials(wifi: &WifiForm) -> Element<'_, EditorMessage> {
    let security_labels: Vec<String> = WifiSecurityChoice::ALL
        .iter()
        .map(|choice| security_label(*choice))
        .collect();

    let mut section = settings::section()
        .title(fl!("wifi"))
        .add(text_row(
            fl!("network-name"),
            String::new(),
            &wifi.ssid,
            EditorMessage::Ssid,
        ))
        .add(dropdown_row(
            fl!("connection-editor", "security"),
            security_labels,
            wifi.security.index(),
            EditorMessage::Security,
        ));

    if wifi.security.requires_psk() {
        section = section.add(secret_row(
            fl!("password"),
            &wifi.password,
            wifi.password_hidden,
            EditorMessage::TogglePasswordVisibility,
            EditorMessage::Password,
        ));
    }

    section.into()
}

fn wifi_hardware(wifi: &WifiForm) -> Element<'_, EditorMessage> {
    let mode_labels: Vec<String> = WifiModeChoice::ALL
        .iter()
        .map(|choice| match choice {
            WifiModeChoice::Infrastructure => fl!("connection-editor", "wifi-mode-infrastructure"),
            WifiModeChoice::Adhoc => fl!("connection-editor", "wifi-mode-adhoc"),
            WifiModeChoice::Ap => fl!("connection-editor", "wifi-mode-ap"),
        })
        .collect();
    let band_labels: Vec<String> = WifiBandChoice::ALL
        .iter()
        .map(|choice| match choice {
            WifiBandChoice::Automatic => fl!("connection-editor", "band-automatic"),
            WifiBandChoice::Bg => fl!("connection-editor", "band-bg"),
            WifiBandChoice::A => fl!("connection-editor", "band-a"),
        })
        .collect();
    let powersave_labels: Vec<String> = PowersaveChoice::ALL
        .iter()
        .map(|choice| match choice {
            PowersaveChoice::Default => fl!("connection-editor", "powersave-default"),
            PowersaveChoice::Ignore => fl!("connection-editor", "powersave-ignore"),
            PowersaveChoice::Disable => fl!("connection-editor", "powersave-disable"),
            PowersaveChoice::Enable => fl!("connection-editor", "powersave-enable"),
        })
        .collect();
    let random_labels: Vec<String> = MacRandomizationChoice::ALL
        .iter()
        .map(|choice| match choice {
            MacRandomizationChoice::Default => fl!("connection-editor", "mac-random-default"),
            MacRandomizationChoice::Never => fl!("connection-editor", "mac-random-never"),
            MacRandomizationChoice::Always => fl!("connection-editor", "mac-random-always"),
        })
        .collect();

    let mut section = settings::section()
        .title(fl!("wifi"))
        .add(text_row(
            fl!("connection-editor", "bssid"),
            String::new(),
            &wifi.bssid,
            EditorMessage::Bssid,
        ))
        .add(toggle_row(
            fl!("connection-editor", "hidden"),
            wifi.hidden,
            EditorMessage::Hidden,
        ))
        .add(dropdown_row(
            fl!("connection-editor", "wifi-mode"),
            mode_labels,
            wifi.mode.index(),
            EditorMessage::WifiMode,
        ))
        .add(dropdown_row(
            fl!("connection-editor", "band"),
            band_labels,
            wifi.band.index(),
            EditorMessage::WifiBand,
        ));

    if wifi.band != WifiBandChoice::Automatic {
        section = section.add(text_row(
            fl!("connection-editor", "channel"),
            String::new(),
            &wifi.channel,
            EditorMessage::WifiChannel,
        ));
    }

    section
        .add(text_row(
            fl!("connection-editor", "mac-address"),
            String::new(),
            &wifi.mac_address,
            EditorMessage::WifiMac,
        ))
        .add(text_row(
            fl!("connection-editor", "cloned-mac"),
            fl!("connection-editor", "cloned-mac-hint"),
            &wifi.cloned_mac,
            EditorMessage::WifiClonedMac,
        ))
        .add(dropdown_row(
            fl!("connection-editor", "mac-randomization"),
            random_labels,
            wifi.mac_randomization.index(),
            EditorMessage::WifiMacRandomization,
        ))
        .add(text_row(
            fl!("connection-editor", "mtu"),
            String::new(),
            &wifi.mtu,
            EditorMessage::WifiMtu,
        ))
        .add(dropdown_row(
            fl!("connection-editor", "powersave"),
            powersave_labels,
            wifi.powersave.index(),
            EditorMessage::WifiPowersave,
        ))
        .add(text_row(
            fl!("connection-editor", "wake-on-wlan"),
            fl!("connection-editor", "wake-on-hint"),
            &wifi.wake_on_wlan,
            EditorMessage::WifiWakeOnWlan,
        ))
        .into()
}

fn mobile_essentials(mobile: &MobileForm) -> Element<'_, EditorMessage> {
    let mut section = settings::section().title(fl!("mobile-broadband"));

    if mobile.mobile_type != "cdma" {
        section = section.add(text_row(
            fl!("connection-editor", "mobile-apn"),
            String::new(),
            &mobile.apn,
            EditorMessage::MobileApn,
        ));
    }

    section
        .add(text_row(
            fl!("username"),
            String::new(),
            &mobile.username,
            EditorMessage::MobileUsername,
        ))
        .add(secret_row(
            fl!("password"),
            &mobile.password,
            mobile.password_hidden,
            EditorMessage::MobileTogglePasswordVisibility,
            EditorMessage::MobilePassword,
        ))
        .into()
}

fn mobile_hardware(mobile: &MobileForm) -> Element<'_, EditorMessage> {
    let type_labels = vec![
        fl!("connection-editor", "mobile-type-gsm"),
        fl!("connection-editor", "mobile-type-cdma"),
    ];
    let selected = if mobile.mobile_type == "cdma" {
        Some(1)
    } else {
        Some(0)
    };

    settings::section()
        .title(fl!("mobile-broadband"))
        .add(dropdown_row(
            fl!("connection-editor", "mobile-type"),
            type_labels,
            selected,
            EditorMessage::MobileType,
        ))
        .add(text_row(
            fl!("connection-editor", "mobile-number"),
            String::new(),
            &mobile.number,
            EditorMessage::MobileNumber,
        ))
        .into()
}

fn vpn_essentials(vpn: &VpnForm) -> Element<'_, EditorMessage> {
    if vpn.service_type == "wireguard" {
        return settings::section()
            .title(fl!("vpn"))
            .add(secret_row(
                fl!("connection-editor", "wg-private-key"),
                &vpn.private_key,
                vpn.private_key_hidden,
                EditorMessage::VpnWgTogglePrivateKeyVisibility,
                EditorMessage::VpnWgPrivateKey,
            ))
            .into();
    }

    settings::section()
        .title(fl!("vpn"))
        .add(text_row(
            fl!("connection-editor", "vpn-gateway"),
            String::new(),
            &vpn.gateway,
            EditorMessage::VpnGateway,
        ))
        .add(text_row(
            fl!("connection-editor", "vpn-user-name"),
            String::new(),
            &vpn.user_name,
            EditorMessage::VpnUserName,
        ))
        .add(secret_row(
            fl!("password"),
            &vpn.password,
            vpn.password_hidden,
            EditorMessage::VpnTogglePasswordVisibility,
            EditorMessage::VpnPassword,
        ))
        .into()
}

fn wireguard_hardware(vpn: &VpnForm) -> Element<'_, EditorMessage> {
    settings::section()
        .title(fl!("vpn"))
        .add(text_row(
            fl!("connection-editor", "wg-listen-port"),
            String::new(),
            &vpn.wg_listen_port,
            EditorMessage::VpnWgListenPort,
        ))
        .add(text_row(
            fl!("connection-editor", "mtu"),
            String::new(),
            &vpn.wg_mtu,
            EditorMessage::VpnWgMtu,
        ))
        .into()
}

fn ethernet_section(ethernet: &EthernetForm) -> Element<'_, EditorMessage> {
    let duplex_labels: Vec<String> = DuplexChoice::ALL
        .iter()
        .map(|choice| match choice {
            DuplexChoice::Automatic => fl!("connection-editor", "duplex-automatic"),
            DuplexChoice::Full => fl!("connection-editor", "duplex-full"),
            DuplexChoice::Half => fl!("connection-editor", "duplex-half"),
        })
        .collect();

    settings::section()
        .title(fl!("connection-editor", "ethernet"))
        .add(text_row(
            fl!("connection-editor", "mac-address"),
            String::new(),
            &ethernet.mac_address,
            EditorMessage::EthMac,
        ))
        .add(text_row(
            fl!("connection-editor", "cloned-mac"),
            fl!("connection-editor", "cloned-mac-hint"),
            &ethernet.cloned_mac,
            EditorMessage::EthClonedMac,
        ))
        .add(text_row(
            fl!("connection-editor", "mtu"),
            String::new(),
            &ethernet.mtu,
            EditorMessage::EthMtu,
        ))
        .add(toggle_row(
            fl!("connection-editor", "auto-negotiate"),
            ethernet.auto_negotiate,
            EditorMessage::EthAutoNegotiate,
        ))
        .add(text_row(
            fl!("connection-editor", "speed"),
            String::new(),
            &ethernet.speed,
            EditorMessage::EthSpeed,
        ))
        .add(dropdown_row(
            fl!("connection-editor", "duplex"),
            duplex_labels,
            ethernet.duplex.index(),
            EditorMessage::EthDuplex,
        ))
        .add(text_row(
            fl!("connection-editor", "wake-on-lan"),
            fl!("connection-editor", "wake-on-hint"),
            &ethernet.wake_on_lan,
            EditorMessage::EthWakeOnLan,
        ))
        .into()
}

/// Inner-auth choices valid for each outer EAP method.
pub fn phase2_options(method: EapMethodChoice) -> &'static [Phase2Choice] {
    match method {
        EapMethodChoice::Peap => &[Phase2Choice::Mschapv2, Phase2Choice::Md5, Phase2Choice::Gtc],
        EapMethodChoice::Ttls => &[
            Phase2Choice::Mschapv2,
            Phase2Choice::Pap,
            Phase2Choice::Chap,
            Phase2Choice::Md5,
            Phase2Choice::Gtc,
        ],
        EapMethodChoice::Tls => &[],
    }
}

fn phase2_label(choice: Phase2Choice) -> String {
    match choice {
        Phase2Choice::Mschapv2 => fl!("connection-editor", "phase2-mschapv2"),
        Phase2Choice::Pap => fl!("connection-editor", "phase2-pap"),
        Phase2Choice::Chap => fl!("connection-editor", "phase2-chap"),
        Phase2Choice::Md5 => fl!("connection-editor", "phase2-md5"),
        Phase2Choice::Gtc => fl!("connection-editor", "phase2-gtc"),
    }
}

fn enterprise_section(
    kind: ConnectionKind,
    enterprise: &EnterpriseForm,
) -> Element<'_, EditorMessage> {
    let mut section = settings::section().title(fl!("connection-editor", "eap"));

    if kind == ConnectionKind::Wired {
        section = section.add(toggle_row(
            fl!("connection-editor", "eap-enabled"),
            enterprise.enabled,
            EditorMessage::EapEnabled,
        ));
    }

    if kind == ConnectionKind::Wired && !enterprise.enabled {
        return section.into();
    }

    let method_labels: Vec<String> = EapMethodChoice::ALL
        .iter()
        .map(|choice| match choice {
            EapMethodChoice::Peap => fl!("connection-editor", "eap-peap"),
            EapMethodChoice::Ttls => fl!("connection-editor", "eap-ttls"),
            EapMethodChoice::Tls => fl!("connection-editor", "eap-tls"),
        })
        .collect();

    section = section.add(dropdown_row(
        fl!("connection-editor", "eap-method"),
        method_labels,
        enterprise.method.index(),
        EditorMessage::EapMethod,
    ));

    let tls = enterprise.method == EapMethodChoice::Tls;

    if !tls {
        let options = phase2_options(enterprise.method);
        section = section
            .add(dropdown_row(
                fl!("connection-editor", "eap-phase2"),
                options.iter().map(|choice| phase2_label(*choice)).collect(),
                options.iter().position(|choice| *choice == enterprise.phase2),
                EditorMessage::EapPhase2,
            ))
            .add(text_row(
                fl!("connection-editor", "eap-anonymous-identity"),
                String::new(),
                &enterprise.anonymous_identity,
                EditorMessage::EapAnonymousIdentity,
            ));
    }

    section = section.add(text_row(
        fl!("connection-editor", "eap-identity"),
        String::new(),
        &enterprise.identity,
        EditorMessage::EapIdentity,
    ));

    if !tls {
        section = section.add(secret_row(
            fl!("password"),
            &enterprise.password,
            enterprise.password_hidden,
            EditorMessage::EapTogglePasswordVisibility,
            EditorMessage::EapPassword,
        ));
    }

    section = section
        .add(text_row(
            fl!("connection-editor", "eap-domain-suffix-match"),
            String::new(),
            &enterprise.domain_suffix_match,
            EditorMessage::EapDomainSuffixMatch,
        ))
        .add(browse_row(
            fl!("connection-editor", "eap-ca-cert"),
            fl!("connection-editor", "eap-path-hint"),
            &enterprise.ca_cert,
            EditorMessage::EapCaCert,
            BrowseTarget::EapCa,
        ))
        .add(toggle_row(
            fl!("connection-editor", "eap-system-ca-certs"),
            enterprise.system_ca_certs,
            EditorMessage::EapSystemCaCerts,
        ));

    if tls {
        section = section
            .add(browse_row(
                fl!("connection-editor", "eap-client-cert"),
                fl!("connection-editor", "eap-path-hint"),
                &enterprise.client_cert,
                EditorMessage::EapClientCert,
                BrowseTarget::EapClient,
            ))
            .add(browse_row(
                fl!("connection-editor", "eap-private-key"),
                fl!("connection-editor", "eap-path-hint"),
                &enterprise.private_key,
                EditorMessage::EapPrivateKey,
                BrowseTarget::EapKey,
            ))
            .add(secret_row(
                fl!("connection-editor", "eap-private-key-password"),
                &enterprise.private_key_password,
                enterprise.private_key_password_hidden,
                EditorMessage::EapToggleKeyPasswordVisibility,
                EditorMessage::EapPrivateKeyPassword,
            ));
    }

    section.into()
}

fn vpn_section(vpn: &VpnForm) -> Element<'_, EditorMessage> {
    if vpn.service_type == "wireguard" {
        return wireguard_section(vpn);
    }
    if vpn.service_type.contains("openvpn") {
        return openvpn_section(vpn);
    }

    let mut section = settings::section().title(fl!("vpn"));

    if !vpn.service_type.is_empty() {
        section = section.add(
            settings::item::builder(fl!("connection-editor", "vpn-service"))
                .control(widget::text::body(vpn.service_type.as_str())),
        );
    }

    section
        .add(text_row(
            fl!("connection-editor", "vpn-gateway"),
            String::new(),
            &vpn.gateway,
            EditorMessage::VpnGateway,
        ))
        .add(text_row(
            fl!("connection-editor", "vpn-user-name"),
            String::new(),
            &vpn.user_name,
            EditorMessage::VpnUserName,
        ))
        .add(secret_row(
            fl!("password"),
            &vpn.password,
            vpn.password_hidden,
            EditorMessage::VpnTogglePasswordVisibility,
            EditorMessage::VpnPassword,
        ))
        .add(toggle_row(
            fl!("connection-editor", "vpn-persistent"),
            vpn.persistent,
            EditorMessage::VpnPersistent,
        ))
        .add(lines_row(
            fl!("connection-editor", "vpn-data"),
            fl!("connection-editor", "vpn-data-hint"),
            &vpn.data_lines,
            EditorMessage::VpnDataLine,
        ))
        .into()
}

fn ovpn_message(message: impl Fn(String) -> OvpnMessage + 'static) -> impl Fn(String) -> EditorMessage {
    move |value| EditorMessage::Ovpn(message(value))
}

fn openvpn_section(vpn: &VpnForm) -> Element<'_, EditorMessage> {
    let ovpn = &vpn.ovpn;
    let type_labels: Vec<String> = OvpnConnectionType::ALL
        .iter()
        .map(|choice| match choice {
            OvpnConnectionType::Password => fl!("connection-editor", "ovpn-type-password"),
            OvpnConnectionType::Tls => fl!("connection-editor", "ovpn-type-tls"),
            OvpnConnectionType::PasswordTls => fl!("connection-editor", "ovpn-type-password-tls"),
            OvpnConnectionType::StaticKey => fl!("connection-editor", "ovpn-type-static-key"),
        })
        .collect();
    let proxy_labels: Vec<String> = OvpnProxyType::ALL
        .iter()
        .map(|choice| match choice {
            OvpnProxyType::None => fl!("connection-editor", "proxy-none"),
            OvpnProxyType::Http => fl!("connection-editor", "ovpn-proxy-http"),
            OvpnProxyType::Socks => fl!("connection-editor", "ovpn-proxy-socks"),
        })
        .collect();

    let uses_password = matches!(
        ovpn.connection_type,
        OvpnConnectionType::Password | OvpnConnectionType::PasswordTls
    );
    let uses_certs = matches!(
        ovpn.connection_type,
        OvpnConnectionType::Tls | OvpnConnectionType::PasswordTls
    );
    let static_key = ovpn.connection_type == OvpnConnectionType::StaticKey;

    let mut section = settings::section()
        .title(fl!("vpn"))
        .add(
            settings::item::builder(fl!("connection-editor", "vpn-service"))
                .control(widget::text::body(vpn.service_type.as_str())),
        )
        .add(text_row(
            fl!("connection-editor", "vpn-gateway"),
            String::new(),
            &vpn.gateway,
            EditorMessage::VpnGateway,
        ))
        .add(dropdown_row(
            fl!("connection-editor", "ovpn-connection-type"),
            type_labels,
            ovpn.connection_type.index(),
            |index| EditorMessage::Ovpn(OvpnMessage::ConnectionType(index)),
        ));

    if uses_password {
        section = section
            .add(text_row(
                fl!("connection-editor", "vpn-user-name"),
                String::new(),
                &vpn.user_name,
                EditorMessage::VpnUserName,
            ))
            .add(secret_row(
                fl!("password"),
                &vpn.password,
                vpn.password_hidden,
                EditorMessage::VpnTogglePasswordVisibility,
                EditorMessage::VpnPassword,
            ));
    }

    if !static_key {
        section = section.add(browse_row(
            fl!("connection-editor", "ovpn-ca"),
            fl!("connection-editor", "eap-path-hint"),
            &ovpn.ca,
            ovpn_message(OvpnMessage::Ca),
            BrowseTarget::OvpnCa,
        ));
    }

    if uses_certs {
        section = section
            .add(browse_row(
                fl!("connection-editor", "ovpn-cert"),
                fl!("connection-editor", "eap-path-hint"),
                &ovpn.cert,
                ovpn_message(OvpnMessage::Cert),
                BrowseTarget::OvpnCert,
            ))
            .add(browse_row(
                fl!("connection-editor", "ovpn-key"),
                fl!("connection-editor", "eap-path-hint"),
                &ovpn.key,
                ovpn_message(OvpnMessage::Key),
                BrowseTarget::OvpnKey,
            ))
            .add(secret_row(
                fl!("connection-editor", "eap-private-key-password"),
                &ovpn.key_password,
                ovpn.key_password_hidden,
                EditorMessage::Ovpn(OvpnMessage::ToggleKeyPasswordVisibility),
                ovpn_message(OvpnMessage::KeyPassword),
            ));
    }

    section = section
        .add(browse_row(
            if static_key {
                fl!("connection-editor", "ovpn-static-key")
            } else {
                fl!("connection-editor", "ovpn-tls-auth")
            },
            fl!("connection-editor", "eap-path-hint"),
            &ovpn.tls_auth,
            ovpn_message(OvpnMessage::TlsAuth),
            BrowseTarget::OvpnTlsAuth,
        ))
        .add(text_row(
            fl!("connection-editor", "ovpn-ta-dir"),
            fl!("connection-editor", "ovpn-ta-dir-hint"),
            &ovpn.ta_dir,
            ovpn_message(OvpnMessage::TaDir),
        ))
        .add(browse_row(
            fl!("connection-editor", "ovpn-tls-crypt"),
            fl!("connection-editor", "eap-path-hint"),
            &ovpn.tls_crypt,
            ovpn_message(OvpnMessage::TlsCrypt),
            BrowseTarget::OvpnTlsCrypt,
        ))
        .add(text_row(
            fl!("connection-editor", "ovpn-tls-crypt-v2"),
            fl!("connection-editor", "eap-path-hint"),
            &ovpn.tls_crypt_v2,
            ovpn_message(OvpnMessage::TlsCryptV2),
        ))
        .add(toggle_row(
            fl!("connection-editor", "ovpn-proto-tcp"),
            ovpn.proto_tcp,
            |value| EditorMessage::Ovpn(OvpnMessage::ProtoTcp(value)),
        ))
        .add(text_row(
            fl!("connection-editor", "ovpn-cipher"),
            String::new(),
            &ovpn.cipher,
            ovpn_message(OvpnMessage::Cipher),
        ))
        .add(text_row(
            fl!("connection-editor", "ovpn-auth"),
            String::new(),
            &ovpn.auth,
            ovpn_message(OvpnMessage::Auth),
        ))
        .add(text_row(
            fl!("connection-editor", "ovpn-tunnel-mtu"),
            String::new(),
            &ovpn.tunnel_mtu,
            ovpn_message(OvpnMessage::TunnelMtu),
        ))
        .add(text_row(
            fl!("connection-editor", "ovpn-compress"),
            String::new(),
            &ovpn.compress,
            ovpn_message(OvpnMessage::Compress),
        ))
        .add(dropdown_row(
            fl!("connection-editor", "ovpn-proxy-type"),
            proxy_labels,
            ovpn.proxy_type.index(),
            |index| EditorMessage::Ovpn(OvpnMessage::ProxyType(index)),
        ));

    if ovpn.proxy_type != OvpnProxyType::None {
        section = section
            .add(text_row(
                fl!("connection-editor", "ovpn-proxy-server"),
                String::new(),
                &ovpn.proxy_server,
                ovpn_message(OvpnMessage::ProxyServer),
            ))
            .add(text_row(
                fl!("connection-editor", "ovpn-proxy-port"),
                String::new(),
                &ovpn.proxy_port,
                ovpn_message(OvpnMessage::ProxyPort),
            ));
    }
    if ovpn.proxy_type == OvpnProxyType::Http {
        section = section.add(text_row(
            fl!("connection-editor", "ovpn-proxy-username"),
            String::new(),
            &ovpn.http_proxy_username,
            ovpn_message(OvpnMessage::HttpProxyUsername),
        ));
    }

    section
        .add(toggle_row(
            fl!("connection-editor", "vpn-persistent"),
            vpn.persistent,
            EditorMessage::VpnPersistent,
        ))
        .add(lines_row(
            fl!("connection-editor", "vpn-data"),
            fl!("connection-editor", "vpn-data-hint"),
            &vpn.data_lines,
            EditorMessage::VpnDataLine,
        ))
        .into()
}

fn wireguard_section(vpn: &VpnForm) -> Element<'_, EditorMessage> {
    let spacing = cosmic::theme::spacing();

    let section = settings::section()
        .title(fl!("vpn"))
        .add(text_row(
            fl!("connection-editor", "wg-listen-port"),
            String::new(),
            &vpn.wg_listen_port,
            EditorMessage::VpnWgListenPort,
        ))
        .add(text_row(
            fl!("connection-editor", "mtu"),
            String::new(),
            &vpn.wg_mtu,
            EditorMessage::VpnWgMtu,
        ))
        .add(text_row(
            fl!("connection-editor", "wg-fwmark"),
            String::new(),
            &vpn.wg_fwmark,
            EditorMessage::VpnWgFwmark,
        ))
        .add(secret_row(
            fl!("connection-editor", "wg-private-key"),
            &vpn.private_key,
            vpn.private_key_hidden,
            EditorMessage::VpnWgTogglePrivateKeyVisibility,
            EditorMessage::VpnWgPrivateKey,
        ))
        .add(toggle_row(
            fl!("connection-editor", "wg-peer-routes"),
            vpn.peer_routes,
            EditorMessage::VpnWgPeerRoutes,
        ));

    let mut sections = column::with_capacity(vpn.peers.len() + 2)
        .spacing(spacing.space_m)
        .push(section);

    // One section per peer plus a trailing blank one for adding.
    for index in 0..=vpn.peers.len() {
        sections = sections.push(wireguard_peer_section(index, vpn.peers.get(index)));
    }

    sections.into()
}

fn wireguard_peer_section(index: usize, peer: Option<&WgPeerForm>) -> Element<'_, EditorMessage> {
    let field = move |field: WgPeerField| {
        move |value: String| EditorMessage::VpnWgPeer(index, field, value)
    };
    let text = |select: fn(&WgPeerForm) -> &str| peer.map_or("", select);

    settings::section()
        .title(fl!(
            "connection-editor",
            "wg-peer",
            number = ((index + 1) as u32)
        ))
        .add(text_row(
            fl!("connection-editor", "wg-peer-public-key"),
            String::new(),
            text(|peer| &peer.public_key),
            field(WgPeerField::PublicKey),
        ))
        .add(text_row(
            fl!("connection-editor", "wg-peer-endpoint"),
            fl!("connection-editor", "wg-peer-endpoint-hint"),
            text(|peer| &peer.endpoint),
            field(WgPeerField::Endpoint),
        ))
        .add(text_row(
            fl!("connection-editor", "wg-peer-allowed-ips"),
            fl!("connection-editor", "wg-peer-allowed-ips-hint"),
            text(|peer| &peer.allowed_ips),
            field(WgPeerField::AllowedIps),
        ))
        .add(
            settings::item::builder(fl!("connection-editor", "wg-peer-preshared-key")).control(
                widget::text_input::secure_input(
                    "",
                    text(|peer| &peer.preshared_key),
                    None,
                    true,
                )
                .on_input(field(WgPeerField::PresharedKey))
                .width(Length::Fill),
            ),
        )
        .add(text_row(
            fl!("connection-editor", "wg-peer-keepalive"),
            String::new(),
            text(|peer| &peer.keepalive),
            field(WgPeerField::Keepalive),
        ))
        .into()
}

fn proxy_options() -> [ProxyMethodChoice; 3] {
    [
        ProxyMethodChoice::None,
        ProxyMethodChoice::Auto,
        ProxyMethodChoice::Manual,
    ]
}

fn proxy_section(proxy: &ProxyForm) -> Element<'_, EditorMessage> {
    let options = proxy_options();
    let labels: Vec<String> = options
        .iter()
        .map(|choice| match choice {
            ProxyMethodChoice::Auto => fl!("connection-editor", "proxy-auto"),
            ProxyMethodChoice::Manual => fl!("connection-editor", "proxy-manual"),
            _ => fl!("connection-editor", "proxy-none"),
        })
        .collect();

    let mut section = settings::section()
        .title(fl!("connection-editor", "proxy"))
        .add(dropdown_row(
            fl!("connection-editor", "method"),
            labels,
            options.iter().position(|choice| *choice == proxy.method),
            EditorMessage::ProxyMethod,
        ));

    if proxy.method == ProxyMethodChoice::Auto {
        section = section
            .add(text_row(
                fl!("connection-editor", "proxy-pac-url"),
                String::new(),
                &proxy.pac_url,
                EditorMessage::ProxyPacUrl,
            ))
            .add(text_row(
                fl!("connection-editor", "proxy-pac-script"),
                String::new(),
                &proxy.pac_script,
                EditorMessage::ProxyPacScript,
            ))
            .add(toggle_row(
                fl!("connection-editor", "proxy-browser-only"),
                proxy.browser_only,
                EditorMessage::ProxyBrowserOnly,
            ));
    } else if proxy.method == ProxyMethodChoice::Manual {
        section = section.add(toggle_row(
            fl!("connection-editor", "proxy-browser-only"),
            proxy.browser_only,
            EditorMessage::ProxyBrowserOnly,
        ));
    }

    section.into()
}

fn ip_message(ipv4: bool, message: IpMessage) -> EditorMessage {
    if ipv4 {
        EditorMessage::Ipv4(message)
    } else {
        EditorMessage::Ipv6(message)
    }
}

fn ip_method_label(method: IpMethodChoice) -> String {
    match method {
        IpMethodChoice::Auto => fl!("connection-editor", "method-auto"),
        IpMethodChoice::Dhcp => fl!("connection-editor", "method-dhcp"),
        IpMethodChoice::Manual => fl!("connection-editor", "method-manual"),
        IpMethodChoice::LinkLocal => fl!("connection-editor", "method-link-local"),
        IpMethodChoice::Shared => fl!("connection-editor", "method-shared"),
        IpMethodChoice::Disabled => fl!("connection-editor", "method-disabled"),
        IpMethodChoice::Ignore => fl!("connection-editor", "method-ignore"),
    }
}

fn ip_method_section<'a>(
    title: String,
    family: &'a IpFamilyForm,
    ipv4: bool,
) -> Element<'a, EditorMessage> {
    let options = if ipv4 {
        IpMethodChoice::ipv4_options()
    } else {
        IpMethodChoice::ipv6_options()
    };
    let labels: Vec<String> = options.iter().map(|m| ip_method_label(*m)).collect();
    let selected = options.iter().position(|m| *m == family.method);

    settings::section()
        .title(title)
        .add(dropdown_row(
            fl!("connection-editor", "method"),
            labels,
            selected,
            move |index| ip_message(ipv4, IpMessage::Method(index)),
        ))
        .into()
}

fn ip_section<'a>(
    title: String,
    family: &'a IpFamilyForm,
    ipv4: bool,
) -> Element<'a, EditorMessage> {
    let options = if ipv4 {
        IpMethodChoice::ipv4_options()
    } else {
        IpMethodChoice::ipv6_options()
    };
    let labels: Vec<String> = options.iter().map(|m| ip_method_label(*m)).collect();
    let selected = options.iter().position(|m| *m == family.method);

    let mut section = settings::section().title(title).add(dropdown_row(
        fl!("connection-editor", "method"),
        labels,
        selected,
        move |index| ip_message(ipv4, IpMessage::Method(index)),
    ));

    let manual = family.method == IpMethodChoice::Manual;
    let configurable = matches!(
        family.method,
        IpMethodChoice::Auto | IpMethodChoice::Dhcp | IpMethodChoice::Manual
    );

    if manual {
        let address_hint = if ipv4 {
            fl!("connection-editor", "addresses-hint-ipv4")
        } else {
            fl!("connection-editor", "addresses-hint-ipv6")
        };
        let address_msg: fn(usize, String) -> EditorMessage = if ipv4 {
            |index, value| EditorMessage::Ipv4(IpMessage::Address(index, value))
        } else {
            |index, value| EditorMessage::Ipv6(IpMessage::Address(index, value))
        };

        section = section
            .add(lines_row(
                fl!("connection-editor", "addresses"),
                address_hint,
                &family.addresses,
                address_msg,
            ))
            .add(text_row(
                fl!("connection-editor", "gateway"),
                String::new(),
                &family.gateway,
                move |value| ip_message(ipv4, IpMessage::Gateway(value)),
            ));
    }

    if configurable {
        let route_msg: fn(usize, String) -> EditorMessage = if ipv4 {
            |index, value| EditorMessage::Ipv4(IpMessage::Route(index, value))
        } else {
            |index, value| EditorMessage::Ipv6(IpMessage::Route(index, value))
        };

        section = section
            .add(text_row(
                fl!("connection-editor", "dns"),
                String::new(),
                &family.dns,
                move |value| ip_message(ipv4, IpMessage::Dns(value)),
            ))
            .add(text_row(
                fl!("connection-editor", "dns-search"),
                String::new(),
                &family.dns_search,
                move |value| ip_message(ipv4, IpMessage::DnsSearch(value)),
            ))
            .add(lines_row(
                fl!("connection-editor", "routes"),
                fl!("connection-editor", "routes-hint"),
                &family.routes,
                route_msg,
            ))
            .add(text_row(
                fl!("connection-editor", "route-metric"),
                String::new(),
                &family.route_metric,
                move |value| ip_message(ipv4, IpMessage::RouteMetric(value)),
            ))
            .add(toggle_row(
                fl!("connection-editor", "never-default"),
                family.never_default,
                move |value| ip_message(ipv4, IpMessage::NeverDefault(value)),
            ))
            .add(toggle_row(
                fl!("connection-editor", "ignore-auto-dns"),
                family.ignore_auto_dns,
                move |value| ip_message(ipv4, IpMessage::IgnoreAutoDns(value)),
            ))
            .add(toggle_row(
                fl!("connection-editor", "ignore-auto-routes"),
                family.ignore_auto_routes,
                move |value| ip_message(ipv4, IpMessage::IgnoreAutoRoutes(value)),
            ));
    }

    if matches!(family.method, IpMethodChoice::Auto | IpMethodChoice::Dhcp) {
        section = section
            .add(text_row(
                fl!("connection-editor", "dhcp-hostname"),
                String::new(),
                &family.dhcp_hostname,
                move |value| ip_message(ipv4, IpMessage::DhcpHostname(value)),
            ))
            .add(toggle_row(
                fl!("connection-editor", "dhcp-send-hostname"),
                family.dhcp_send_hostname,
                move |value| ip_message(ipv4, IpMessage::DhcpSendHostname(value)),
            ))
            .add(text_row(
                fl!("connection-editor", "dhcp-timeout"),
                String::new(),
                &family.dhcp_timeout,
                move |value| ip_message(ipv4, IpMessage::DhcpTimeout(value)),
            ));
        section = if ipv4 {
            section.add(text_row(
                fl!("connection-editor", "dhcp-client-id"),
                String::new(),
                &family.dhcp_client_id,
                |value| ip_message(true, IpMessage::DhcpClientId(value)),
            ))
        } else {
            section.add(text_row(
                fl!("connection-editor", "dhcp-duid"),
                String::new(),
                &family.dhcp_duid,
                |value| ip_message(false, IpMessage::DhcpDuid(value)),
            ))
        };
    }

    if !ipv4
        && !matches!(
            family.method,
            IpMethodChoice::Disabled | IpMethodChoice::Ignore
        )
    {
        let privacy_labels: Vec<String> = Ip6PrivacyChoice::ALL
            .iter()
            .map(|choice| match choice {
                Ip6PrivacyChoice::Unknown => fl!("connection-editor", "ip6-privacy-unknown"),
                Ip6PrivacyChoice::Disabled => fl!("connection-editor", "ip6-privacy-disabled"),
                Ip6PrivacyChoice::PreferPublic => fl!("connection-editor", "ip6-privacy-public"),
                Ip6PrivacyChoice::PreferTemp => fl!("connection-editor", "ip6-privacy-temp"),
            })
            .collect();
        let gen_labels: Vec<String> = AddrGenModeChoice::ALL
            .iter()
            .map(|choice| match choice {
                AddrGenModeChoice::Eui64 => fl!("connection-editor", "addr-gen-eui64"),
                AddrGenModeChoice::StablePrivacy => {
                    fl!("connection-editor", "addr-gen-stable-privacy")
                }
                AddrGenModeChoice::DefaultOrEui64 => {
                    fl!("connection-editor", "addr-gen-default-or-eui64")
                }
                AddrGenModeChoice::Default => fl!("connection-editor", "addr-gen-default"),
            })
            .collect();
        section = section
            .add(dropdown_row(
                fl!("connection-editor", "ip6-privacy"),
                privacy_labels,
                family.ip6_privacy.index(),
                |index| ip_message(false, IpMessage::Ip6Privacy(index)),
            ))
            .add(dropdown_row(
                fl!("connection-editor", "addr-gen-mode"),
                gen_labels,
                family.addr_gen_mode.index(),
                |index| ip_message(false, IpMessage::AddrGenMode(index)),
            ));
    }

    if !matches!(
        family.method,
        IpMethodChoice::Disabled | IpMethodChoice::Ignore
    ) {
        section = section.add(toggle_row(
            fl!("connection-editor", "require-ip"),
            !family.may_fail,
            move |value| ip_message(ipv4, IpMessage::Required(value)),
        ));
    }

    section.into()
}

// ---------------------------------------------------------------------------
// Message handling
// ---------------------------------------------------------------------------

fn with_wifi(form: &mut EditorForm, f: impl FnOnce(&mut WifiForm)) {
    if let Some(wifi) = form.wifi.as_mut() {
        f(wifi);
    }
}

fn with_ethernet(form: &mut EditorForm, f: impl FnOnce(&mut EthernetForm)) {
    if let Some(ethernet) = form.ethernet.as_mut() {
        f(ethernet);
    }
}

fn with_mobile(form: &mut EditorForm, f: impl FnOnce(&mut MobileForm)) {
    if let Some(mobile) = form.mobile.as_mut() {
        f(mobile);
    }
}

fn with_enterprise(form: &mut EditorForm, f: impl FnOnce(&mut EnterpriseForm)) {
    if let Some(enterprise) = form.enterprise.as_mut() {
        f(enterprise);
    }
}

fn with_vpn(form: &mut EditorForm, f: impl FnOnce(&mut VpnForm)) {
    if let Some(vpn) = form.vpn.as_mut() {
        f(vpn);
    }
}

fn apply_ip_message(family: &mut IpFamilyForm, ipv4: bool, message: IpMessage) {
    match message {
        IpMessage::Method(index) => {
            let options = if ipv4 {
                IpMethodChoice::ipv4_options()
            } else {
                IpMethodChoice::ipv6_options()
            };
            if let Some(method) = options.get(index) {
                family.method = *method;
            }
        }
        IpMessage::Address(index, value) => set_line(&mut family.addresses, index, value),
        IpMessage::Gateway(value) => family.gateway = value,
        IpMessage::Dns(value) => family.dns = value,
        IpMessage::DnsSearch(value) => family.dns_search = value,
        IpMessage::Route(index, value) => set_line(&mut family.routes, index, value),
        IpMessage::NeverDefault(value) => family.never_default = value,
        IpMessage::IgnoreAutoDns(value) => family.ignore_auto_dns = value,
        IpMessage::IgnoreAutoRoutes(value) => family.ignore_auto_routes = value,
        IpMessage::Required(value) => family.may_fail = !value,
        IpMessage::RouteMetric(value) => family.route_metric = value,
        IpMessage::DhcpHostname(value) => family.dhcp_hostname = value,
        IpMessage::DhcpSendHostname(value) => family.dhcp_send_hostname = value,
        IpMessage::DhcpTimeout(value) => family.dhcp_timeout = value,
        IpMessage::DhcpClientId(value) => family.dhcp_client_id = value,
        IpMessage::DhcpDuid(value) => family.dhcp_duid = value,
        IpMessage::Ip6Privacy(index) => family.ip6_privacy = Ip6PrivacyChoice::from_index(index),
        IpMessage::AddrGenMode(index) => {
            family.addr_gen_mode = AddrGenModeChoice::from_index(index);
        }
    }
}

fn set_peer_field(peers: &mut Vec<WgPeerForm>, index: usize, field: WgPeerField, value: String) {
    if index >= peers.len() {
        peers.push(WgPeerForm::default());
    }
    let Some(peer) = peers.get_mut(index) else {
        return;
    };
    match field {
        WgPeerField::PublicKey => peer.public_key = value,
        WgPeerField::Endpoint => peer.endpoint = value,
        WgPeerField::AllowedIps => peer.allowed_ips = value,
        WgPeerField::PresharedKey => peer.preshared_key = value,
        WgPeerField::Keepalive => peer.keepalive = value,
    }
    // Clearing every field of a row removes the peer.
    peers.retain(|peer| !peer.is_blank());
}

fn apply_ovpn_message(vpn: &mut VpnForm, message: OvpnMessage) {
    let ovpn = &mut vpn.ovpn;
    match message {
        OvpnMessage::ConnectionType(index) => {
            ovpn.connection_type = OvpnConnectionType::from_index(index);
        }
        OvpnMessage::ProtoTcp(value) => ovpn.proto_tcp = value,
        OvpnMessage::Cipher(value) => ovpn.cipher = value,
        OvpnMessage::Auth(value) => ovpn.auth = value,
        OvpnMessage::TunnelMtu(value) => ovpn.tunnel_mtu = value,
        OvpnMessage::Ca(value) => ovpn.ca = value,
        OvpnMessage::Cert(value) => ovpn.cert = value,
        OvpnMessage::Key(value) => ovpn.key = value,
        OvpnMessage::KeyPassword(value) => ovpn.key_password = value,
        OvpnMessage::ToggleKeyPasswordVisibility => {
            ovpn.key_password_hidden = !ovpn.key_password_hidden;
        }
        OvpnMessage::TlsAuth(value) => ovpn.tls_auth = value,
        OvpnMessage::TaDir(value) => ovpn.ta_dir = value,
        OvpnMessage::TlsCrypt(value) => ovpn.tls_crypt = value,
        OvpnMessage::TlsCryptV2(value) => ovpn.tls_crypt_v2 = value,
        OvpnMessage::Compress(value) => ovpn.compress = value,
        OvpnMessage::ProxyType(index) => ovpn.proxy_type = OvpnProxyType::from_index(index),
        OvpnMessage::ProxyServer(value) => ovpn.proxy_server = value,
        OvpnMessage::ProxyPort(value) => ovpn.proxy_port = value,
        OvpnMessage::HttpProxyUsername(value) => ovpn.http_proxy_username = value,
    }
}

fn apply_file_picked(form: &mut EditorForm, target: BrowseTarget, path: String) {
    match target {
        BrowseTarget::EapCa => with_enterprise(form, |eap| eap.ca_cert = path),
        BrowseTarget::EapClient => with_enterprise(form, |eap| eap.client_cert = path),
        BrowseTarget::EapKey => with_enterprise(form, |eap| eap.private_key = path),
        BrowseTarget::OvpnCa => with_vpn(form, |vpn| vpn.ovpn.ca = path),
        BrowseTarget::OvpnCert => with_vpn(form, |vpn| vpn.ovpn.cert = path),
        BrowseTarget::OvpnKey => with_vpn(form, |vpn| vpn.ovpn.key = path),
        BrowseTarget::OvpnTlsAuth => with_vpn(form, |vpn| vpn.ovpn.tls_auth = path),
        BrowseTarget::OvpnTlsCrypt => with_vpn(form, |vpn| vpn.ovpn.tls_crypt = path),
    }
}

/// Applies an [`EditorMessage`] to the form. Returns the action the parent
/// should take for Save/Cancel.
pub fn apply_message(form: &mut EditorForm, message: EditorMessage) -> Action {
    match message {
        EditorMessage::OpenPanel(panel) => form.open_panel(panel),
        EditorMessage::ClosePanel => form.close_panel(),
        EditorMessage::Name(value) => form.name = value,
        EditorMessage::Autoconnect(value) => form.autoconnect = value,
        EditorMessage::AutoconnectPriority(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                form.autoconnect_priority = 0;
            } else if let Ok(priority) = trimmed.parse::<i32>() {
                form.autoconnect_priority = priority;
            }
        }
        EditorMessage::InterfaceName(value) => form.interface_name = value,
        EditorMessage::AllUsers(value) => form.all_users = value,
        EditorMessage::Metered(index) => form.metered = MeteredChoice::from_index(index),
        EditorMessage::Zone(value) => form.zone = value,
        EditorMessage::Secondaries(value) => form.secondaries = value,
        EditorMessage::Mdns(index) => form.mdns = ResolveModeChoice::from_index(index),
        EditorMessage::Llmnr(index) => form.llmnr = ResolveModeChoice::from_index(index),
        EditorMessage::DnsOverTls(index) => {
            form.dns_over_tls = DnsOverTlsChoice::from_index(index);
        }
        EditorMessage::Lldp(index) => form.lldp = LldpChoice::from_index(index),

        EditorMessage::Ssid(value) => with_wifi(form, |wifi| wifi.ssid = value),
        EditorMessage::Security(index) => {
            with_wifi(form, |wifi| wifi.security = WifiSecurityChoice::from_index(index));
        }
        EditorMessage::Password(value) => with_wifi(form, |wifi| wifi.password = value),
        EditorMessage::TogglePasswordVisibility => {
            with_wifi(form, |wifi| wifi.password_hidden = !wifi.password_hidden);
        }
        EditorMessage::Hidden(value) => with_wifi(form, |wifi| wifi.hidden = value),
        EditorMessage::Bssid(value) => with_wifi(form, |wifi| wifi.bssid = value),
        EditorMessage::WifiMode(index) => {
            with_wifi(form, |wifi| wifi.mode = WifiModeChoice::from_index(index));
        }
        EditorMessage::WifiBand(index) => {
            with_wifi(form, |wifi| wifi.band = WifiBandChoice::from_index(index));
        }
        EditorMessage::WifiChannel(value) => with_wifi(form, |wifi| wifi.channel = value),
        EditorMessage::WifiMac(value) => with_wifi(form, |wifi| wifi.mac_address = value),
        EditorMessage::WifiClonedMac(value) => with_wifi(form, |wifi| wifi.cloned_mac = value),
        EditorMessage::WifiMacRandomization(index) => {
            with_wifi(form, |wifi| {
                wifi.mac_randomization = MacRandomizationChoice::from_index(index);
            });
        }
        EditorMessage::WifiMtu(value) => with_wifi(form, |wifi| wifi.mtu = value),
        EditorMessage::WifiPowersave(index) => {
            with_wifi(form, |wifi| wifi.powersave = PowersaveChoice::from_index(index));
        }
        EditorMessage::WifiWakeOnWlan(value) => {
            with_wifi(form, |wifi| wifi.wake_on_wlan = value);
        }

        EditorMessage::EthMac(value) => with_ethernet(form, |eth| eth.mac_address = value),
        EditorMessage::EthClonedMac(value) => with_ethernet(form, |eth| eth.cloned_mac = value),
        EditorMessage::EthMtu(value) => with_ethernet(form, |eth| eth.mtu = value),
        EditorMessage::EthAutoNegotiate(value) => {
            with_ethernet(form, |eth| eth.auto_negotiate = value);
        }
        EditorMessage::EthSpeed(value) => with_ethernet(form, |eth| eth.speed = value),
        EditorMessage::EthWakeOnLan(value) => {
            with_ethernet(form, |eth| eth.wake_on_lan = value);
        }
        EditorMessage::EthDuplex(index) => {
            with_ethernet(form, |eth| eth.duplex = DuplexChoice::from_index(index));
        }

        EditorMessage::MobileApn(value) => with_mobile(form, |mobile| mobile.apn = value),
        EditorMessage::MobileNumber(value) => with_mobile(form, |mobile| mobile.number = value),
        EditorMessage::MobileUsername(value) => with_mobile(form, |mobile| mobile.username = value),
        EditorMessage::MobilePassword(value) => with_mobile(form, |mobile| mobile.password = value),
        EditorMessage::MobileTogglePasswordVisibility => {
            with_mobile(form, |mobile| {
                mobile.password_hidden = !mobile.password_hidden;
            });
        }
        EditorMessage::MobileType(index) => with_mobile(form, |mobile| {
            mobile.mobile_type = if index == 1 {
                "cdma".into()
            } else {
                "gsm".into()
            };
        }),

        EditorMessage::EapEnabled(value) => with_enterprise(form, |eap| eap.enabled = value),
        EditorMessage::EapMethod(index) => with_enterprise(form, |eap| {
            eap.method = EapMethodChoice::from_index(index);
            let options = phase2_options(eap.method);
            if !options.is_empty() && !options.contains(&eap.phase2) {
                eap.phase2 = options[0];
            }
        }),
        EditorMessage::EapPhase2(index) => with_enterprise(form, |eap| {
            if let Some(choice) = phase2_options(eap.method).get(index) {
                eap.phase2 = *choice;
            }
        }),
        EditorMessage::EapIdentity(value) => with_enterprise(form, |eap| eap.identity = value),
        EditorMessage::EapAnonymousIdentity(value) => {
            with_enterprise(form, |eap| eap.anonymous_identity = value);
        }
        EditorMessage::EapPassword(value) => with_enterprise(form, |eap| eap.password = value),
        EditorMessage::EapTogglePasswordVisibility => {
            with_enterprise(form, |eap| eap.password_hidden = !eap.password_hidden);
        }
        EditorMessage::EapDomainSuffixMatch(value) => {
            with_enterprise(form, |eap| eap.domain_suffix_match = value);
        }
        EditorMessage::EapCaCert(value) => with_enterprise(form, |eap| eap.ca_cert = value),
        EditorMessage::EapSystemCaCerts(value) => {
            with_enterprise(form, |eap| eap.system_ca_certs = value);
        }
        EditorMessage::EapClientCert(value) => {
            with_enterprise(form, |eap| eap.client_cert = value);
        }
        EditorMessage::EapPrivateKey(value) => {
            with_enterprise(form, |eap| eap.private_key = value);
        }
        EditorMessage::EapPrivateKeyPassword(value) => {
            with_enterprise(form, |eap| eap.private_key_password = value);
        }
        EditorMessage::EapToggleKeyPasswordVisibility => with_enterprise(form, |eap| {
            eap.private_key_password_hidden = !eap.private_key_password_hidden;
        }),

        EditorMessage::VpnUserName(value) => with_vpn(form, |vpn| vpn.user_name = value),
        EditorMessage::VpnPassword(value) => with_vpn(form, |vpn| vpn.password = value),
        EditorMessage::VpnTogglePasswordVisibility => {
            with_vpn(form, |vpn| vpn.password_hidden = !vpn.password_hidden);
        }
        EditorMessage::VpnGateway(value) => with_vpn(form, |vpn| vpn.gateway = value),
        EditorMessage::VpnPersistent(value) => with_vpn(form, |vpn| vpn.persistent = value),
        EditorMessage::VpnDataLine(index, value) => {
            with_vpn(form, |vpn| set_line(&mut vpn.data_lines, index, value));
        }
        EditorMessage::VpnWgListenPort(value) => {
            with_vpn(form, |vpn| vpn.wg_listen_port = value);
        }
        EditorMessage::VpnWgMtu(value) => with_vpn(form, |vpn| vpn.wg_mtu = value),
        EditorMessage::VpnWgFwmark(value) => with_vpn(form, |vpn| vpn.wg_fwmark = value),
        EditorMessage::VpnWgPrivateKey(value) => with_vpn(form, |vpn| vpn.private_key = value),
        EditorMessage::VpnWgTogglePrivateKeyVisibility => {
            with_vpn(form, |vpn| vpn.private_key_hidden = !vpn.private_key_hidden);
        }
        EditorMessage::VpnWgPeerRoutes(value) => with_vpn(form, |vpn| vpn.peer_routes = value),
        EditorMessage::VpnWgPeer(index, field, value) => {
            with_vpn(form, |vpn| set_peer_field(&mut vpn.peers, index, field, value));
        }
        EditorMessage::Ovpn(message) => with_vpn(form, |vpn| apply_ovpn_message(vpn, message)),
        EditorMessage::Browse(target) => return Action::Browse(target),
        EditorMessage::FilePicked { target, path } => apply_file_picked(form, target, path),

        EditorMessage::ProxyMethod(index) => {
            if let Some(method) = proxy_options().get(index) {
                form.proxy.method = *method;
            }
        }
        EditorMessage::ProxyBrowserOnly(value) => form.proxy.browser_only = value,
        EditorMessage::ProxyPacUrl(value) => form.proxy.pac_url = value,
        EditorMessage::ProxyPacScript(value) => form.proxy.pac_script = value,

        EditorMessage::Ipv4(message) => apply_ip_message(&mut form.ipv4, true, message),
        EditorMessage::Ipv6(message) => apply_ip_message(&mut form.ipv6, false, message),
        EditorMessage::Save => return Action::Save,
        EditorMessage::Cancel => return Action::Cancel,
    }
    Action::None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Save,
    Cancel,
    /// The parent should open a file chooser and answer with
    /// [`EditorMessage::FilePicked`].
    Browse(BrowseTarget),
}
