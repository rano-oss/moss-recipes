// Copyright 2026 System76 <info@system76.com>

use std::collections::{BTreeMap, HashMap};
use std::fmt::Display;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use nmrs::builders::{ConnectionBuilder, WifiConnectionBuilder};
use nmrs::models::{FromSetting, IpRoute, IpSettings, Property};
use nmrs::raw::zvariant::{Dict, OwnedValue, Signature, Value};
use nmrs::{SavedConnection, SettingsPatch, SettingsSummary, WifiKeyMgmt};

use super::form::{
    AddrGenModeChoice, ConnectionKind, DnsOverTlsChoice, DuplexChoice, EapMethodChoice,
    EditorBaseline, EditorForm, EditorMode, EditorPanel, EnterpriseForm, EthernetForm,
    IpFamilyForm, IpMethodChoice, Ip6PrivacyChoice, LldpChoice, MacRandomizationChoice,
    MeteredChoice, MobileForm, OpenVpnForm, OvpnConnectionType, OvpnProxyType, Phase2Choice,
    PowersaveChoice, ProxyForm, ProxyMethodChoice, ResolveModeChoice, VpnForm, WgPeerForm,
    WifiBandChoice, WifiForm, WifiModeChoice, WifiSecurityChoice,
};

type Raw = HashMap<String, HashMap<String, OwnedValue>>;
type Section = HashMap<&'static str, Value<'static>>;
type Sections = HashMap<&'static str, Section>;

const WIFI: &str = "802-11-wireless";
const WIFI_SEC: &str = "802-11-wireless-security";
const EAP: &str = "802-1x";
const ETHERNET: &str = "802-3-ethernet";
const WEP_KEYS: [&str; 7] = [
    "wep-key0",
    "wep-key1",
    "wep-key2",
    "wep-key3",
    "wep-key-type",
    "wep-tx-keyidx",
    "wep-key-flags",
];
const CLONED_MAC_KEYWORDS: [&str; 5] = ["preserve", "permanent", "random", "stable", "stable-ssid"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValidationError {
    EmptyName,
    EmptySsid,
    PasswordRequired,
    InvalidIpv4Address,
    InvalidIpv4Gateway,
    InvalidIpv4Dns,
    InvalidIpv4Route,
    InvalidIpv6Address,
    InvalidIpv6Gateway,
    InvalidIpv6Dns,
    InvalidIpv6Route,
    InvalidMac,
    InvalidNumber,
    InvalidVpnData,
    EmptyVpnService,
    EmptyVpnGateway,
    UnsupportedVpnCreate,
    InvalidWireguardPeer,
}

impl ValidationError {
    pub fn message(&self) -> String {
        match self {
            Self::EmptyName => fl!("connection-editor", "error-empty-name"),
            Self::EmptySsid => fl!("connection-editor", "error-empty-ssid"),
            Self::PasswordRequired => fl!("connection-editor", "error-password-required"),
            Self::InvalidIpv4Address => fl!("connection-editor", "error-invalid-ipv4-address"),
            Self::InvalidIpv4Gateway => fl!("connection-editor", "error-invalid-ipv4-gateway"),
            Self::InvalidIpv4Dns => fl!("connection-editor", "error-invalid-ipv4-dns"),
            Self::InvalidIpv4Route => fl!("connection-editor", "error-invalid-ipv4-route"),
            Self::InvalidIpv6Address => fl!("connection-editor", "error-invalid-ipv6-address"),
            Self::InvalidIpv6Gateway => fl!("connection-editor", "error-invalid-ipv6-gateway"),
            Self::InvalidIpv6Dns => fl!("connection-editor", "error-invalid-ipv6-dns"),
            Self::InvalidIpv6Route => fl!("connection-editor", "error-invalid-ipv6-route"),
            Self::InvalidMac => fl!("connection-editor", "error-invalid-mac"),
            Self::InvalidNumber => fl!("connection-editor", "error-invalid-number"),
            Self::InvalidVpnData => fl!("connection-editor", "error-invalid-vpn-data"),
            Self::EmptyVpnService => fl!("connection-editor", "error-empty-vpn-service"),
            Self::EmptyVpnGateway => fl!("connection-editor", "error-empty-vpn-gateway"),
            Self::UnsupportedVpnCreate => fl!("connection-editor", "error-unsupported-vpn-create"),
            Self::InvalidWireguardPeer => fl!("connection-editor", "error-invalid-wg-peer"),
        }
    }
}

pub fn validate_form(form: &EditorForm) -> Result<(), ValidationError> {
    if form.name.trim().is_empty() && !matches!(form.kind, ConnectionKind::Wifi) {
        return Err(ValidationError::EmptyName);
    }

    if let Some(wifi) = &form.wifi {
        if wifi.ssid.trim().is_empty() {
            return Err(ValidationError::EmptySsid);
        }
        if wifi.security.requires_psk() && wifi.password.is_empty() && password_required(form) {
            return Err(ValidationError::PasswordRequired);
        }
        validate_mac(&wifi.bssid)?;
        validate_mac(&wifi.mac_address)?;
        validate_cloned_mac(&wifi.cloned_mac)?;
        validate_number::<u32>(&wifi.channel)?;
        validate_number::<u32>(&wifi.mtu)?;
        validate_number::<u32>(&wifi.wake_on_wlan)?;
    }

    if let Some(ethernet) = &form.ethernet {
        validate_mac(&ethernet.mac_address)?;
        validate_cloned_mac(&ethernet.cloned_mac)?;
        validate_number::<u32>(&ethernet.mtu)?;
        validate_number::<u32>(&ethernet.speed)?;
        validate_number::<u32>(&ethernet.wake_on_lan)?;
    }

    if let Some(vpn) = &form.vpn {
        validate_number::<u32>(&vpn.wg_listen_port)?;
        validate_number::<u32>(&vpn.wg_mtu)?;
        validate_number::<u32>(&vpn.wg_fwmark)?;
        parse_vpn_data(&vpn.data_lines)?;
        if is_openvpn(vpn) {
            validate_number::<u32>(&vpn.ovpn.tunnel_mtu)?;
            validate_number::<u32>(&vpn.ovpn.proxy_port)?;
            if !matches!(vpn.ovpn.ta_dir.trim(), "" | "0" | "1") {
                return Err(ValidationError::InvalidNumber);
            }
        }
        if is_native_wireguard(vpn) {
            for peer in &vpn.peers {
                validate_number::<u32>(&peer.keepalive)?;
                if peer.public_key.trim().is_empty() && !peer.is_blank() {
                    return Err(ValidationError::InvalidWireguardPeer);
                }
            }
        }
    }

    validate_ip_family(&form.ipv4, true)?;
    validate_ip_family(&form.ipv6, false)?;
    Ok(())
}

/// A password is mandatory on create and when an edit switches from a
/// non-password security type to one that needs a key.
fn password_required(form: &EditorForm) -> bool {
    match &form.mode {
        EditorMode::Create => true,
        EditorMode::Edit { .. } => form
            .baseline
            .as_ref()
            .and_then(|baseline| baseline.wifi.as_ref())
            .is_some_and(|baseline| !baseline.security.requires_psk()),
    }
}

fn validate_number<T: FromStr>(input: &str) -> Result<(), ValidationError> {
    let input = input.trim();
    if input.is_empty() || input.parse::<T>().is_ok() {
        Ok(())
    } else {
        Err(ValidationError::InvalidNumber)
    }
}

fn validate_mac(input: &str) -> Result<(), ValidationError> {
    if input.trim().is_empty() || parse_mac(input).is_ok() {
        Ok(())
    } else {
        Err(ValidationError::InvalidMac)
    }
}

fn validate_cloned_mac(input: &str) -> Result<(), ValidationError> {
    let trimmed = input.trim();
    if CLONED_MAC_KEYWORDS.contains(&trimmed) {
        Ok(())
    } else {
        validate_mac(trimmed)
    }
}

fn validate_ip_family(family: &IpFamilyForm, ipv4: bool) -> Result<(), ValidationError> {
    let manual = family.method == IpMethodChoice::Manual;
    let dynamic = matches!(family.method, IpMethodChoice::Auto | IpMethodChoice::Dhcp);
    if !manual && !dynamic {
        return Ok(());
    }

    validate_number::<i64>(&family.route_metric)?;
    validate_number::<i32>(&family.dhcp_timeout)?;

    if manual {
        if !matches!(parse_addresses(&family.addresses, ipv4), Ok(addresses) if !addresses.is_empty())
        {
            return Err(if ipv4 {
                ValidationError::InvalidIpv4Address
            } else {
                ValidationError::InvalidIpv6Address
            });
        }

        if !family.gateway.trim().is_empty() && !is_ip(family.gateway.trim(), ipv4) {
            return Err(if ipv4 {
                ValidationError::InvalidIpv4Gateway
            } else {
                ValidationError::InvalidIpv6Gateway
            });
        }
    }

    if split_list(&family.dns).into_iter().any(|dns| !is_ip(dns, ipv4)) {
        return Err(if ipv4 {
            ValidationError::InvalidIpv4Dns
        } else {
            ValidationError::InvalidIpv6Dns
        });
    }

    if parse_routes(&family.routes, ipv4).is_err() {
        return Err(if ipv4 {
            ValidationError::InvalidIpv4Route
        } else {
            ValidationError::InvalidIpv6Route
        });
    }

    Ok(())
}

fn is_ip(input: &str, ipv4: bool) -> bool {
    if ipv4 {
        Ipv4Addr::from_str(input).is_ok()
    } else {
        Ipv6Addr::from_str(input).is_ok()
    }
}

// ---------------------------------------------------------------------------
// Reading profiles
// ---------------------------------------------------------------------------

/// Key lookup shared by a decoded [`SavedConnection`] and a raw `GetSettings` map.
trait Props {
    fn prop<T: FromSetting>(&self, property: Property<T>) -> Option<T>;
    fn has_section(&self, section: &str) -> bool;
}

impl Props for SavedConnection {
    fn prop<T: FromSetting>(&self, property: Property<T>) -> Option<T> {
        self.get_property(property)
    }

    fn has_section(&self, section: &str) -> bool {
        SavedConnection::has_section(self, section)
    }
}

impl Props for Raw {
    fn prop<T: FromSetting>(&self, property: Property<T>) -> Option<T> {
        self.get(property.section())?
            .get(property.key())
            .and_then(T::from_setting)
    }

    fn has_section(&self, section: &str) -> bool {
        self.contains_key(section)
    }
}

fn read_text<P: Props>(src: &P, section: &'static str, key: &'static str) -> String {
    src.prop(Property::<String>::new(section, key))
        .unwrap_or_default()
}

fn read_number<P: Props>(src: &P, section: &'static str, key: &'static str) -> Option<String> {
    src.prop(Property::<u32>::new(section, key))
        .map(|value| value.to_string())
}

/// MACs are stored as `ay`; some profiles carry them as strings.
fn read_mac<P: Props>(src: &P, section: &'static str, key: &'static str) -> Option<String> {
    src.prop(Property::<Vec<u8>>::new(section, key))
        .filter(|bytes| bytes.len() == 6)
        .map(|bytes| format_mac(&bytes))
        .or_else(|| src.prop(Property::<String>::new(section, key)))
}

/// Certificate and key paths are stored as NUL-terminated `file://` URIs.
fn read_cert<P: Props>(src: &P, section: &'static str, key: &'static str) -> String {
    let Some(bytes) = src.prop(Property::<Vec<u8>>::new(section, key)) else {
        return String::new();
    };
    let Ok(uri) = String::from_utf8(bytes) else {
        return String::new();
    };
    let uri = uri.trim_end_matches('\0');
    if let Some(path) = uri.strip_prefix("file://") {
        path.to_string()
    } else if uri.starts_with("pkcs11:") {
        uri.to_string()
    } else {
        String::new()
    }
}

pub fn form_from_saved(saved: &SavedConnection) -> Result<EditorForm, String> {
    let kind = match saved.connection_type.as_str() {
        "802-11-wireless" => ConnectionKind::Wifi,
        "802-3-ethernet" => ConnectionKind::Wired,
        "vpn" | "wireguard" => ConnectionKind::Vpn,
        "gsm" | "cdma" => ConnectionKind::Mobile,
        other => return Err(format!("unsupported connection type: {other}")),
    };

    let (title, parent_title) = match kind {
        ConnectionKind::Wifi => (fl!("connection-editor", "edit-wifi"), fl!("wifi")),
        ConnectionKind::Wired => (fl!("connection-editor", "edit-wired"), fl!("wired")),
        ConnectionKind::Vpn => (fl!("connection-editor", "edit-vpn"), fl!("vpn")),
        ConnectionKind::Mobile => (
            fl!("connection-editor", "edit-mobile"),
            fl!("mobile-broadband"),
        ),
    };

    let mut ipv4 = saved
        .ipv4
        .as_ref()
        .map(ip_family_from_settings)
        .unwrap_or_else(IpFamilyForm::auto);
    fill_ip_extras(&mut ipv4, saved, "ipv4");

    let mut ipv6 = saved
        .ipv6
        .as_ref()
        .map(ip_family_from_settings)
        .unwrap_or_else(IpFamilyForm::ipv6_default);
    fill_ip_extras(&mut ipv6, saved, "ipv6");

    let mut form = EditorForm {
        mode: EditorMode::Edit {
            uuid: saved.uuid.clone(),
        },
        kind,
        panel: EditorPanel::Main,
        title,
        parent_title,
        name: saved.id.clone(),
        autoconnect: saved.autoconnect,
        autoconnect_priority: saved.autoconnect_priority,
        interface_name: saved.interface_name.clone().unwrap_or_default(),
        all_users: saved.permissions.is_empty(),
        metered: MeteredChoice::Unknown,
        zone: String::new(),
        secondaries: String::new(),
        mdns: ResolveModeChoice::default(),
        llmnr: ResolveModeChoice::default(),
        dns_over_tls: DnsOverTlsChoice::default(),
        lldp: LldpChoice::default(),
        wifi: wifi_from_saved(saved),
        ethernet: matches!(kind, ConnectionKind::Wired).then(|| ethernet_from_saved(saved)),
        mobile: mobile_from_saved(saved),
        enterprise: matches!(kind, ConnectionKind::Wifi | ConnectionKind::Wired)
            .then(|| enterprise_from_props(saved)),
        vpn: vpn_from_saved(saved),
        proxy: proxy_from_props(saved),
        ipv4,
        ipv6,
        baseline: None,
        error: None,
        saving: false,
    };
    fill_connection(&mut form, saved);
    form.baseline = Some(form.baseline_from_self());
    Ok(form)
}

/// Fills 802-1x, vpn.data, proxy, ethernet/wifi keys, and IP extras from a raw
/// `GetSettings` map, then refreshes the baseline.
pub fn enrich_from_raw_settings(form: &mut EditorForm, raw: &Raw) {
    fill_connection(form, raw);
    form.all_users = raw
        .prop(Property::<Vec<String>>::new("connection", "permissions"))
        .unwrap_or_default()
        .is_empty();

    if let Some(wifi) = form.wifi.as_mut() {
        fill_wifi_props(wifi, raw);
    }
    if let Some(ethernet) = form.ethernet.as_mut() {
        fill_ethernet_props(ethernet, raw);
    }
    if form.enterprise.is_some() {
        form.enterprise = Some(enterprise_from_props(raw));
    }
    if let Some(vpn) = form.vpn.as_mut() {
        fill_vpn_props(vpn, raw);
    }
    form.proxy = proxy_from_props(raw);
    fill_ip_extras(&mut form.ipv4, raw, "ipv4");
    fill_ip_extras(&mut form.ipv6, raw, "ipv6");
    form.baseline = Some(form.baseline_from_self());
}

fn fill_connection<P: Props>(form: &mut EditorForm, src: &P) {
    form.metered = MeteredChoice::from_nm(src.prop(Property::<i32>::new("connection", "metered")));
    form.zone = read_text(src, "connection", "zone");
    form.secondaries = src
        .prop(Property::<Vec<String>>::new("connection", "secondaries"))
        .unwrap_or_default()
        .join(", ");
    form.mdns = ResolveModeChoice::from_nm(src.prop(Property::<i32>::new("connection", "mdns")));
    form.llmnr = ResolveModeChoice::from_nm(src.prop(Property::<i32>::new("connection", "llmnr")));
    form.dns_over_tls =
        DnsOverTlsChoice::from_nm(src.prop(Property::<i32>::new("connection", "dns-over-tls")));
    form.lldp = LldpChoice::from_nm(src.prop(Property::<i32>::new("connection", "lldp")));
}

fn wifi_from_saved(saved: &SavedConnection) -> Option<WifiForm> {
    let SettingsSummary::Wifi {
        ssid,
        mode,
        security,
        band,
        channel,
        bssid,
        hidden,
        mac_randomization,
        ..
    } = &saved.summary
    else {
        return None;
    };

    let security = match security.as_ref().map(|sec| sec.key_mgmt) {
        None => WifiSecurityChoice::Open,
        Some(WifiKeyMgmt::Sae) => WifiSecurityChoice::Sae,
        Some(WifiKeyMgmt::WpaEap) => WifiSecurityChoice::WpaEap,
        Some(WifiKeyMgmt::Wep) => WifiSecurityChoice::Wep,
        Some(WifiKeyMgmt::None)
            if saved.has_section(WIFI_SEC)
                && saved
                    .prop(Property::<String>::new(WIFI_SEC, "key-mgmt"))
                    .as_deref()
                    == Some("none") =>
        {
            WifiSecurityChoice::Wep
        }
        Some(WifiKeyMgmt::None | WifiKeyMgmt::Owe | WifiKeyMgmt::OweTransitionMode) => {
            WifiSecurityChoice::Open
        }
        Some(_) => WifiSecurityChoice::WpaPsk,
    };

    let mut wifi = WifiForm {
        ssid: ssid.clone(),
        security,
        hidden: *hidden,
        bssid: bssid.clone().unwrap_or_default(),
        mode: WifiModeChoice::from_nm(mode.as_deref()),
        band: WifiBandChoice::from_nm(band.as_deref()),
        channel: channel.map(|value| value.to_string()).unwrap_or_default(),
        mac_randomization: match mac_randomization.as_deref() {
            Some("1" | "never") => MacRandomizationChoice::Never,
            Some("2" | "always") => MacRandomizationChoice::Always,
            _ => MacRandomizationChoice::Default,
        },
        ..WifiForm::default()
    };
    fill_wifi_props(&mut wifi, saved);
    Some(wifi)
}

fn fill_wifi_props<P: Props>(wifi: &mut WifiForm, src: &P) {
    if let Some(bssid) = read_mac(src, WIFI, "bssid") {
        wifi.bssid = bssid;
    }
    if let Some(hidden) = src.prop(Property::<bool>::new(WIFI, "hidden")) {
        wifi.hidden = hidden;
    }
    if let Some(mode) = src.prop(Property::<String>::new(WIFI, "mode")) {
        wifi.mode = WifiModeChoice::from_nm(Some(&mode));
    }
    if let Some(band) = src.prop(Property::<String>::new(WIFI, "band")) {
        wifi.band = WifiBandChoice::from_nm(Some(&band));
    }
    if let Some(channel) = read_number(src, WIFI, "channel") {
        wifi.channel = channel;
    }
    if let Some(value) = src.prop(Property::<u32>::new(WIFI, "mac-address-randomization")) {
        wifi.mac_randomization = MacRandomizationChoice::from_nm(Some(value));
    }
    wifi.mac_address = read_mac(src, WIFI, "mac-address").unwrap_or_default();
    wifi.cloned_mac = read_text(src, WIFI, "cloned-mac-address");
    wifi.mtu = read_number(src, WIFI, "mtu").unwrap_or_default();
    wifi.powersave = PowersaveChoice::from_nm(src.prop(Property::<u32>::new(WIFI, "powersave")));
    wifi.wake_on_wlan = read_number(src, WIFI, "wake-on-wlan").unwrap_or_default();
}

fn ethernet_from_saved(saved: &SavedConnection) -> EthernetForm {
    let mut ethernet = EthernetForm {
        auto_negotiate: false,
        ..EthernetForm::default()
    };
    if let SettingsSummary::Ethernet {
        mac_address,
        auto_negotiate,
        speed_mbps,
        mtu,
        ..
    } = &saved.summary
    {
        ethernet.mac_address = mac_address.clone().unwrap_or_default();
        ethernet.auto_negotiate = auto_negotiate.unwrap_or(false);
        ethernet.speed = speed_mbps.map(|value| value.to_string()).unwrap_or_default();
        ethernet.mtu = mtu.map(|value| value.to_string()).unwrap_or_default();
    }
    fill_ethernet_props(&mut ethernet, saved);
    ethernet
}

fn fill_ethernet_props<P: Props>(ethernet: &mut EthernetForm, src: &P) {
    if let Some(mac) = read_mac(src, ETHERNET, "mac-address") {
        ethernet.mac_address = mac;
    }
    if let Some(value) = src.prop(Property::<bool>::new(ETHERNET, "auto-negotiate")) {
        ethernet.auto_negotiate = value;
    }
    if let Some(speed) = read_number(src, ETHERNET, "speed") {
        ethernet.speed = speed;
    }
    if let Some(mtu) = read_number(src, ETHERNET, "mtu") {
        ethernet.mtu = mtu;
    }
    ethernet.cloned_mac = read_text(src, ETHERNET, "cloned-mac-address");
    ethernet.duplex = DuplexChoice::from_nm(
        src.prop(Property::<String>::new(ETHERNET, "duplex"))
            .as_deref(),
    );
    ethernet.wake_on_lan = read_number(src, ETHERNET, "wake-on-lan").unwrap_or_default();
}

fn enterprise_from_props<P: Props>(src: &P) -> EnterpriseForm {
    let eap = src
        .prop(Property::<Vec<String>>::new(EAP, "eap"))
        .unwrap_or_default();
    let phase2 = src
        .prop(Property::<String>::new(EAP, "phase2-auth"))
        .or_else(|| src.prop(Property::<String>::new(EAP, "phase2-autheap")));

    EnterpriseForm {
        enabled: src.has_section(EAP),
        method: EapMethodChoice::from_nm(eap.first().map(String::as_str)),
        phase2: Phase2Choice::from_nm(phase2.as_deref()),
        identity: read_text(src, EAP, "identity"),
        anonymous_identity: read_text(src, EAP, "anonymous-identity"),
        domain_suffix_match: read_text(src, EAP, "domain-suffix-match"),
        ca_cert: read_cert(src, EAP, "ca-cert"),
        client_cert: read_cert(src, EAP, "client-cert"),
        private_key: read_cert(src, EAP, "private-key"),
        system_ca_certs: src
            .prop(Property::<bool>::new(EAP, "system-ca-certs"))
            .unwrap_or(false),
        ..EnterpriseForm::default()
    }
}

fn proxy_from_props<P: Props>(src: &P) -> ProxyForm {
    ProxyForm {
        method: ProxyMethodChoice::from_nm(src.prop(Property::<i32>::new("proxy", "method"))),
        browser_only: src
            .prop(Property::<bool>::new("proxy", "browser-only"))
            .unwrap_or(false),
        pac_url: read_text(src, "proxy", "pac-url"),
        pac_script: read_text(src, "proxy", "pac-script"),
    }
}

fn mobile_from_saved(saved: &SavedConnection) -> Option<MobileForm> {
    match &saved.summary {
        SettingsSummary::Gsm {
            apn, user_name, ..
        } => Some(MobileForm {
            mobile_type: "gsm".into(),
            apn: apn.clone().unwrap_or_default(),
            number: read_text(saved, "gsm", "number"),
            username: user_name.clone().unwrap_or_default(),
            ..MobileForm::default()
        }),
        SettingsSummary::Cdma {
            number, user_name, ..
        } => Some(MobileForm {
            mobile_type: "cdma".into(),
            number: number.clone().unwrap_or_default(),
            username: user_name.clone().unwrap_or_default(),
            ..MobileForm::default()
        }),
        _ => match saved.connection_type.as_str() {
            "gsm" => Some(MobileForm {
                mobile_type: "gsm".into(),
                apn: read_text(saved, "gsm", "apn"),
                number: read_text(saved, "gsm", "number"),
                username: read_text(saved, "gsm", "username"),
                ..MobileForm::default()
            }),
            "cdma" => Some(MobileForm {
                mobile_type: "cdma".into(),
                number: read_text(saved, "cdma", "number"),
                username: read_text(saved, "cdma", "username"),
                ..MobileForm::default()
            }),
            _ => None,
        },
    }
}

fn vpn_from_saved(saved: &SavedConnection) -> Option<VpnForm> {
    let mut vpn = match &saved.summary {
        SettingsSummary::Vpn {
            service_type,
            user_name,
            persistent,
            ..
        } => VpnForm {
            service_type: service_type.clone(),
            user_name: user_name.clone().unwrap_or_default(),
            persistent: *persistent,
            ..VpnForm::default()
        },
        SettingsSummary::WireGuard {
            listen_port,
            mtu,
            fwmark,
            ..
        } => VpnForm {
            service_type: if saved.connection_type == "wireguard" {
                "wireguard".to_string()
            } else {
                read_text(saved, "vpn", "service-type")
            },
            wg_listen_port: listen_port.map(|v| v.to_string()).unwrap_or_default(),
            wg_mtu: mtu.map(|v| v.to_string()).unwrap_or_default(),
            wg_fwmark: fwmark.map(|v| v.to_string()).unwrap_or_default(),
            ..VpnForm::default()
        },
        _ => {
            return matches!(saved.connection_type.as_str(), "vpn" | "wireguard").then(|| {
                let mut vpn = VpnForm {
                    service_type: if saved.connection_type == "wireguard" {
                        "wireguard".to_string()
                    } else {
                        read_text(saved, "vpn", "service-type")
                    },
                    ..VpnForm::default()
                };
                fill_vpn_props(&mut vpn, saved);
                vpn
            });
        }
    };
    fill_vpn_props(&mut vpn, saved);
    Some(vpn)
}

fn fill_vpn_props<P: Props>(vpn: &mut VpnForm, src: &P) {
    if is_native_wireguard(vpn) {
        fill_wireguard_props(vpn, src);
        return;
    }
    if vpn.service_type.is_empty() {
        vpn.service_type = read_text(src, "vpn", "service-type");
    }
    if vpn.user_name.is_empty() {
        vpn.user_name = read_text(src, "vpn", "user-name");
    }
    if let Some(persistent) = src.prop(Property::<bool>::new("vpn", "persistent")) {
        vpn.persistent = persistent;
    }

    let mut data = src
        .prop(Property::<OwnedValue>::new("vpn", "data"))
        .map(|value| string_dict(&value))
        .unwrap_or_default();
    vpn.gateway = data
        .remove(vpn_gateway_key(&vpn.service_type))
        .unwrap_or_default();
    if is_openvpn(vpn) {
        take_openvpn_data(&mut vpn.ovpn, &mut data);
    }
    let mut lines: Vec<String> = data
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    lines.sort();
    vpn.data_lines = lines.join("\n");
}

fn is_openvpn(vpn: &VpnForm) -> bool {
    vpn.service_type.contains("openvpn")
}

fn take_openvpn_data(ovpn: &mut OpenVpnForm, data: &mut HashMap<String, String>) {
    let mut take = |key: &str| data.remove(key).unwrap_or_default();

    ovpn.connection_type = OvpnConnectionType::from_nm(Some(take("connection-type").as_str()));
    ovpn.proto_tcp = take("proto-tcp") == "yes";
    ovpn.cipher = take("cipher");
    ovpn.auth = take("auth");
    ovpn.tunnel_mtu = take("tunnel-mtu");
    ovpn.ca = take("ca");
    ovpn.cert = take("cert");
    ovpn.key = take("key");
    let ta = take("ta");
    let legacy_ta = take("tls-auth");
    ovpn.tls_auth = if ta.is_empty() { legacy_ta } else { ta };
    ovpn.ta_dir = take("ta-dir");
    ovpn.tls_crypt = take("tls-crypt");
    ovpn.tls_crypt_v2 = take("tls-crypt-v2");
    ovpn.compress = take("compress");
    ovpn.proxy_type = OvpnProxyType::from_nm(Some(take("proxy-type").as_str()));
    ovpn.proxy_server = take("proxy-server");
    ovpn.proxy_port = take("proxy-port");
    ovpn.http_proxy_username = take("http-proxy-username");
}

/// Typed OpenVPN fields as `vpn.data` entries (empty values are omitted).
fn openvpn_data(ovpn: &OpenVpnForm) -> BTreeMap<String, String> {
    let mut data = BTreeMap::new();
    let mut put = |key: &str, value: &str| {
        let value = value.trim();
        if !value.is_empty() {
            data.insert(key.to_string(), value.to_string());
        }
    };

    put("connection-type", ovpn.connection_type.as_nm());
    put("proto-tcp", if ovpn.proto_tcp { "yes" } else { "" });
    put("cipher", &ovpn.cipher);
    put("auth", &ovpn.auth);
    put("tunnel-mtu", &ovpn.tunnel_mtu);
    put("ca", &ovpn.ca);
    put("cert", &ovpn.cert);
    put("key", &ovpn.key);
    put("ta", &ovpn.tls_auth);
    put("ta-dir", &ovpn.ta_dir);
    put("tls-crypt", &ovpn.tls_crypt);
    put("tls-crypt-v2", &ovpn.tls_crypt_v2);
    put("compress", &ovpn.compress);
    put("proxy-type", ovpn.proxy_type.as_nm());
    put("proxy-server", &ovpn.proxy_server);
    put("proxy-port", &ovpn.proxy_port);
    put("http-proxy-username", &ovpn.http_proxy_username);
    data
}

fn fill_wireguard_props<P: Props>(vpn: &mut VpnForm, src: &P) {
    vpn.peer_routes = src
        .prop(Property::<bool>::new("wireguard", "peer-routes"))
        .unwrap_or(true);
    if let Some(value) = src.prop(Property::<OwnedValue>::new("wireguard", "peers")) {
        vpn.peers = wireguard_peers(&value);
    }
}

fn string_of(value: Option<&Value<'_>>) -> String {
    match value.map(unbox) {
        Some(Value::Str(value)) => value.to_string(),
        _ => String::new(),
    }
}

fn u32_text(value: Option<&Value<'_>>) -> String {
    match value.map(unbox) {
        Some(Value::U32(value)) if *value > 0 => value.to_string(),
        Some(Value::I32(value)) if *value > 0 => value.to_string(),
        _ => String::new(),
    }
}

/// Parses `wireguard.peers` (`aa{sv}`) into peer rows.
fn wireguard_peers(value: &Value<'_>) -> Vec<WgPeerForm> {
    let Value::Array(peers) = unbox(value) else {
        return Vec::new();
    };
    peers
        .iter()
        .filter_map(|peer| {
            let Value::Dict(dict) = unbox(peer) else {
                return None;
            };
            let mut entries: HashMap<String, &Value<'_>> = HashMap::new();
            for (key, value) in dict.iter() {
                if let Value::Str(key) = unbox(key) {
                    entries.insert(key.to_string(), value);
                }
            }
            let allowed_ips = match entries.get("allowed-ips").map(|value| unbox(value)) {
                Some(Value::Array(ips)) => ips
                    .iter()
                    .filter_map(|ip| match unbox(ip) {
                        Value::Str(ip) => Some(ip.to_string()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => String::new(),
            };
            Some(WgPeerForm {
                public_key: string_of(entries.get("public-key").copied()),
                endpoint: string_of(entries.get("endpoint").copied()),
                allowed_ips,
                preshared_key: string_of(entries.get("preshared-key").copied()),
                keepalive: u32_text(entries.get("persistent-keepalive").copied()),
            })
        })
        .collect()
}

fn is_native_wireguard(vpn: &VpnForm) -> bool {
    vpn.service_type == "wireguard"
}

/// `vpn.data` key that holds the remote host for common NM VPN plugins.
fn vpn_gateway_key(service_type: &str) -> &'static str {
    if service_type.contains("openvpn") {
        "remote"
    } else if service_type.contains("vpnc") {
        "IPSec gateway"
    } else if service_type.contains("strongswan") {
        "address"
    } else {
        "gateway"
    }
}

fn vpn_password_key(service_type: &str) -> &'static str {
    if service_type.contains("vpnc") {
        "Xauth password"
    } else {
        "password"
    }
}

fn ip_family_from_settings<A: Display>(settings: &IpSettings<A>) -> IpFamilyForm {
    IpFamilyForm {
        method: IpMethodChoice::from_nm(&settings.method),
        addresses: settings
            .addresses
            .iter()
            .map(|addr| format!("{}/{}", addr.address, addr.prefix))
            .collect::<Vec<_>>()
            .join("\n"),
        gateway: settings
            .gateway
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default(),
        dns: settings
            .dns
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", "),
        dns_search: settings.dns_search.join(", "),
        routes: settings
            .routes
            .iter()
            .map(format_route)
            .collect::<Vec<_>>()
            .join("\n"),
        never_default: settings.never_default,
        ignore_auto_dns: settings.ignore_auto_dns,
        ..IpFamilyForm::auto()
    }
}

fn format_route<A: Display>(route: &IpRoute<A>) -> String {
    let mut out = format!("{}/{}", route.dest.address, route.dest.prefix);
    if route.next_hop.is_some() || route.metric.is_some() {
        out.push('|');
        if let Some(next_hop) = &route.next_hop {
            out.push_str(&next_hop.to_string());
        }
    }
    if let Some(metric) = route.metric {
        out.push_str(&format!("|{metric}"));
    }
    out
}

fn fill_ip_extras<P: Props>(family: &mut IpFamilyForm, src: &P, section: &'static str) {
    family.ignore_auto_routes = src
        .prop(Property::<bool>::new(section, "ignore-auto-routes"))
        .unwrap_or(false);
    family.may_fail = src
        .prop(Property::<bool>::new(section, "may-fail"))
        .unwrap_or(true);
    family.route_metric = src
        .prop(Property::<i64>::new(section, "route-metric"))
        .filter(|metric| *metric >= 0)
        .map(|metric| metric.to_string())
        .unwrap_or_default();
    family.dhcp_hostname = read_text(src, section, "dhcp-hostname");
    family.dhcp_send_hostname = src
        .prop(Property::<bool>::new(section, "dhcp-send-hostname"))
        .unwrap_or(true);
    family.dhcp_timeout = src
        .prop(Property::<i32>::new(section, "dhcp-timeout"))
        .filter(|timeout| *timeout > 0)
        .map(|timeout| timeout.to_string())
        .unwrap_or_default();
    family.dhcp_client_id = read_text(src, section, "dhcp-client-id");
    family.dhcp_duid = read_text(src, section, "dhcp-duid");
    family.ip6_privacy =
        Ip6PrivacyChoice::from_nm(src.prop(Property::<i32>::new(section, "ip6-privacy")));
    family.addr_gen_mode =
        AddrGenModeChoice::from_nm(src.prop(Property::<i32>::new(section, "addr-gen-mode")));
}

// ---------------------------------------------------------------------------
// Secrets
// ---------------------------------------------------------------------------

fn unbox<'a, 'v>(mut value: &'a Value<'v>) -> &'a Value<'v> {
    while let Value::Value(inner) = value {
        value = inner;
    }
    value
}

fn string_dict(value: &Value<'_>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Value::Dict(dict) = unbox(value) {
        for (key, value) in dict.iter() {
            if let (Value::Str(key), Value::Str(value)) = (unbox(key), unbox(value)) {
                map.insert(key.to_string(), value.to_string());
            }
        }
    }
    map
}

fn string_dict_value(pairs: impl IntoIterator<Item = (String, String)>) -> Value<'static> {
    let mut dict = Dict::new(&Signature::Str, &Signature::Str);
    for (key, value) in pairs {
        let _ = dict.append(Value::from(key), Value::from(value));
    }
    Value::from(dict)
}

fn secret_str(secrets: &Raw, section: &str, key: &str) -> Option<String> {
    match unbox(secrets.get(section)?.get(key)?) {
        Value::Str(value) => Some(value.to_string()),
        _ => None,
    }
}

/// Extracts a Wi-Fi PSK (or WEP key) from a `GetSecrets` response map.
pub fn wifi_psk_from_secrets(secrets: &Raw) -> Option<String> {
    secret_str(secrets, WIFI_SEC, "psk").or_else(|| secret_str(secrets, WIFI_SEC, "wep-key0"))
}

/// Extracts the 802.1X password from a `GetSecrets("802-1x")` response.
pub fn enterprise_password_from_secrets(secrets: &Raw) -> Option<String> {
    secret_str(secrets, EAP, "password")
}

/// Extracts the 802.1X private-key password from a `GetSecrets("802-1x")` response.
pub fn enterprise_key_password_from_secrets(secrets: &Raw) -> Option<String> {
    secret_str(secrets, EAP, "private-key-password")
}

/// Extracts the VPN password from a `GetSecrets("vpn")` response.
pub fn vpn_password_from_secrets(secrets: &Raw) -> Option<String> {
    let map = string_dict(secrets.get("vpn")?.get("secrets")?);
    ["password", "Xauth password"]
        .into_iter()
        .find_map(|key| map.get(key).cloned())
}

/// Extracts the OpenVPN private-key password (`cert-pass`) from a `GetSecrets("vpn")` response.
pub fn openvpn_key_password_from_secrets(secrets: &Raw) -> Option<String> {
    string_dict(secrets.get("vpn")?.get("secrets")?)
        .get("cert-pass")
        .cloned()
}

/// Applies a `GetSecrets("wireguard")` response: the private key and any peer
/// pre-shared keys (matched by public key).
pub fn apply_wireguard_secrets(vpn: &mut VpnForm, secrets: &Raw) {
    if let Some(key) = secret_str(secrets, "wireguard", "private-key") {
        vpn.private_key = key;
    }
    let Some(value) = secrets.get("wireguard").and_then(|section| section.get("peers")) else {
        return;
    };
    for secret_peer in wireguard_peers(value) {
        if secret_peer.preshared_key.is_empty() {
            continue;
        }
        if let Some(peer) = vpn
            .peers
            .iter_mut()
            .find(|peer| peer.public_key == secret_peer.public_key)
        {
            peer.preshared_key = secret_peer.preshared_key;
        }
    }
}

// ---------------------------------------------------------------------------
// Writing profiles
// ---------------------------------------------------------------------------

/// Dirty keys collected from the form before they become a patch or a full dict.
#[derive(Default)]
struct Changes {
    sections: Sections,
    remove: Vec<(&'static str, &'static str)>,
}

impl Changes {
    fn set(&mut self, section: &'static str, key: &'static str, value: impl Into<Value<'static>>) {
        self.sections
            .entry(section)
            .or_default()
            .insert(key, value.into());
    }

    /// An empty `key` removes the whole section.
    fn clear(&mut self, section: &'static str, key: &'static str) {
        self.remove.push((section, key));
    }

    fn clear_all(&mut self, section: &'static str, keys: &[&'static str]) {
        for key in keys {
            self.clear(section, key);
        }
    }

    fn put_text(&mut self, section: &'static str, key: &'static str, value: &str) {
        let value = value.trim();
        if value.is_empty() {
            self.clear(section, key);
        } else {
            self.set(section, key, value.to_string());
        }
    }

    fn text(&mut self, section: &'static str, key: &'static str, new: &str, old: &str) {
        if new.trim() != old.trim() {
            self.put_text(section, key, new);
        }
    }

    fn flag(&mut self, section: &'static str, key: &'static str, new: bool, old: bool) {
        if new != old {
            self.set(section, key, new);
        }
    }

    /// Writes a dropdown value; `unset` is the choice that means "NM default" and
    /// removes the key.
    fn choice<T>(
        &mut self,
        section: &'static str,
        key: &'static str,
        new: T,
        old: T,
        unset: Option<T>,
    ) where
        T: PartialEq + Copy + Into<Value<'static>>,
    {
        if new == old {
            return;
        }
        if unset == Some(new) {
            self.clear(section, key);
        } else {
            self.set(section, key, new);
        }
    }

    fn number<T>(
        &mut self,
        section: &'static str,
        key: &'static str,
        new: &str,
        old: &str,
    ) -> Result<(), ValidationError>
    where
        T: FromStr + Into<Value<'static>>,
    {
        let (new, old) = (new.trim(), old.trim());
        if new == old {
            return Ok(());
        }
        if new.is_empty() {
            self.clear(section, key);
        } else {
            let value: T = new.parse().map_err(|_| ValidationError::InvalidNumber)?;
            self.set(section, key, value);
        }
        Ok(())
    }

    fn mac(
        &mut self,
        section: &'static str,
        key: &'static str,
        new: &str,
        old: &str,
    ) -> Result<(), ValidationError> {
        if new.trim() == old.trim() {
            return Ok(());
        }
        if new.trim().is_empty() {
            self.clear(section, key);
        } else {
            let bytes = parse_mac(new).map_err(|_| ValidationError::InvalidMac)?;
            self.set(section, key, bytes);
        }
        Ok(())
    }

    fn cert(&mut self, section: &'static str, key: &'static str, new: &str, old: &str) {
        let new = new.trim();
        if new == old.trim() {
            return;
        }
        if new.is_empty() {
            self.clear(section, key);
        } else {
            let uri = if new.starts_with("file://") || new.starts_with("pkcs11:") {
                new.to_string()
            } else {
                format!("file://{new}")
            };
            let mut bytes = uri.into_bytes();
            bytes.push(0);
            self.set(section, key, bytes);
        }
    }

    /// Removal wins over merges in `update_saved_connection`, so drop removals
    /// for keys that were also set.
    fn finish(mut self) -> (Sections, Vec<(&'static str, &'static str)>) {
        let sections = &self.sections;
        self.remove.retain(|(section, key)| {
            !sections
                .get(section)
                .is_some_and(|entries| entries.contains_key(key))
        });
        self.remove.sort_unstable();
        self.remove.dedup();
        (self.sections, self.remove)
    }
}

fn current_user_permission() -> String {
    format!(
        "user:{}:",
        std::env::var("USER").unwrap_or_else(|_| "user".into())
    )
}

fn collect_changes(
    form: &EditorForm,
    baseline: Option<&EditorBaseline>,
) -> Result<Changes, ValidationError> {
    let fresh = baseline.is_none();
    let default_base;
    let base = match baseline {
        Some(base) => base,
        None => {
            default_base = EditorForm::create(form.kind).baseline_from_self();
            &default_base
        }
    };

    let mut ch = Changes::default();

    if form.all_users != base.all_users {
        if form.all_users {
            ch.clear("connection", "permissions");
        } else {
            ch.set("connection", "permissions", vec![current_user_permission()]);
        }
    }
    if form.metered != base.metered {
        ch.set("connection", "metered", form.metered.as_nm_i32());
    }
    ch.text("connection", "zone", &form.zone, &base.zone);
    ch.choice(
        "connection",
        "mdns",
        form.mdns.as_nm(),
        base.mdns.as_nm(),
        Some(ResolveModeChoice::Default.as_nm()),
    );
    ch.choice(
        "connection",
        "llmnr",
        form.llmnr.as_nm(),
        base.llmnr.as_nm(),
        Some(ResolveModeChoice::Default.as_nm()),
    );
    ch.choice(
        "connection",
        "dns-over-tls",
        form.dns_over_tls.as_nm(),
        base.dns_over_tls.as_nm(),
        Some(DnsOverTlsChoice::Default.as_nm()),
    );
    ch.choice(
        "connection",
        "lldp",
        form.lldp.as_nm(),
        base.lldp.as_nm(),
        Some(LldpChoice::Default.as_nm()),
    );
    let secondaries = split_list(&form.secondaries);
    if secondaries != split_list(&base.secondaries) {
        if secondaries.is_empty() {
            ch.clear("connection", "secondaries");
        } else {
            let list: Vec<String> = secondaries.into_iter().map(str::to_string).collect();
            ch.set("connection", "secondaries", list);
        }
    }

    if let Some(wifi) = &form.wifi {
        wifi_changes(&mut ch, wifi, base.wifi.as_ref(), fresh)?;
    }
    if let Some(ethernet) = &form.ethernet {
        ethernet_changes(&mut ch, ethernet, base.ethernet.as_ref())?;
    }
    if let Some(mobile) = &form.mobile {
        mobile_changes(&mut ch, mobile, base.mobile.as_ref())?;
    }
    enterprise_changes(&mut ch, form, base);
    if let Some(vpn) = &form.vpn {
        vpn_changes(&mut ch, vpn, base.vpn.as_ref(), fresh)?;
    }
    proxy_changes(&mut ch, &form.proxy, &base.proxy);
    ip_changes(
        &mut ch,
        "ipv4",
        &form.ipv4,
        baseline.map(|b| &b.ipv4),
        true,
    )?;
    ip_changes(
        &mut ch,
        "ipv6",
        &form.ipv6,
        baseline.map(|b| &b.ipv6),
        false,
    )?;
    Ok(ch)
}

fn effective_channel(wifi: &WifiForm) -> &str {
    if wifi.band == WifiBandChoice::Automatic {
        ""
    } else {
        wifi.channel.as_str()
    }
}

fn wep_key_type(key: &str) -> u32 {
    // 1 = raw key (5/13 ASCII or 10/26 hex chars), 2 = passphrase.
    if matches!(key.len(), 5 | 10 | 13 | 26) {
        1
    } else {
        2
    }
}

fn wifi_changes(
    ch: &mut Changes,
    wifi: &WifiForm,
    baseline: Option<&WifiForm>,
    fresh: bool,
) -> Result<(), ValidationError> {
    let base = baseline.cloned().unwrap_or_default();

    if wifi.ssid != base.ssid {
        ch.set(WIFI, "ssid", wifi.ssid.as_bytes().to_vec());
    }
    ch.flag(WIFI, "hidden", wifi.hidden, base.hidden);
    ch.mac(WIFI, "bssid", &wifi.bssid, &base.bssid)?;
    if wifi.mode != base.mode {
        ch.set(WIFI, "mode", wifi.mode.as_nm_str());
    }
    if wifi.band != base.band {
        match wifi.band.as_nm_str() {
            Some(band) => ch.set(WIFI, "band", band),
            None => ch.clear(WIFI, "band"),
        }
    }
    ch.number::<u32>(
        WIFI,
        "channel",
        effective_channel(wifi),
        effective_channel(&base),
    )?;
    ch.mac(WIFI, "mac-address", &wifi.mac_address, &base.mac_address)?;
    ch.text(
        WIFI,
        "cloned-mac-address",
        &wifi.cloned_mac,
        &base.cloned_mac,
    );
    if wifi.mac_randomization != base.mac_randomization {
        ch.set(
            WIFI,
            "mac-address-randomization",
            wifi.mac_randomization.as_nm_u32(),
        );
    }
    ch.number::<u32>(WIFI, "mtu", &wifi.mtu, &base.mtu)?;
    ch.choice(
        WIFI,
        "powersave",
        wifi.powersave.as_nm(),
        base.powersave.as_nm(),
        Some(PowersaveChoice::Default.as_nm()),
    );
    ch.number::<u32>(WIFI, "wake-on-wlan", &wifi.wake_on_wlan, &base.wake_on_wlan)?;

    let security_changed = fresh || wifi.security != base.security;
    let password_changed = wifi.password != base.password && !wifi.password.is_empty();

    if wifi.security == WifiSecurityChoice::Open {
        if security_changed {
            ch.clear(WIFI_SEC, "");
            ch.clear(WIFI, "security");
        }
        return Ok(());
    }

    if security_changed {
        match wifi.security {
            WifiSecurityChoice::Wep => {
                ch.set(WIFI_SEC, "key-mgmt", "none");
                ch.set(WIFI_SEC, "auth-alg", "open");
                ch.clear_all(WIFI_SEC, &["psk", "psk-flags"]);
            }
            WifiSecurityChoice::WpaPsk => {
                ch.set(WIFI_SEC, "key-mgmt", "wpa-psk");
                ch.set(WIFI_SEC, "auth-alg", "open");
                ch.clear_all(WIFI_SEC, &WEP_KEYS);
            }
            WifiSecurityChoice::Sae => {
                ch.set(WIFI_SEC, "key-mgmt", "sae");
                ch.clear(WIFI_SEC, "auth-alg");
                ch.clear_all(WIFI_SEC, &WEP_KEYS);
            }
            WifiSecurityChoice::WpaEap => {
                ch.set(WIFI_SEC, "key-mgmt", "wpa-eap");
                ch.clear_all(WIFI_SEC, &["psk", "psk-flags", "auth-alg"]);
                ch.clear_all(WIFI_SEC, &WEP_KEYS);
            }
            WifiSecurityChoice::Open => {}
        }
    }

    if password_changed {
        match wifi.security {
            WifiSecurityChoice::Wep => {
                ch.set(WIFI_SEC, "wep-key0", wifi.password.clone());
                ch.set(WIFI_SEC, "wep-key-flags", 0u32);
                ch.set(WIFI_SEC, "wep-key-type", wep_key_type(&wifi.password));
                ch.set(WIFI_SEC, "wep-tx-keyidx", 0u32);
            }
            WifiSecurityChoice::WpaPsk | WifiSecurityChoice::Sae => {
                ch.set(WIFI_SEC, "psk", wifi.password.clone());
                ch.set(WIFI_SEC, "psk-flags", 0u32);
            }
            WifiSecurityChoice::WpaEap | WifiSecurityChoice::Open => {}
        }
    }

    Ok(())
}

fn ethernet_changes(
    ch: &mut Changes,
    ethernet: &EthernetForm,
    baseline: Option<&EthernetForm>,
) -> Result<(), ValidationError> {
    let base = baseline.cloned().unwrap_or_default();

    ch.mac(
        ETHERNET,
        "mac-address",
        &ethernet.mac_address,
        &base.mac_address,
    )?;
    ch.text(
        ETHERNET,
        "cloned-mac-address",
        &ethernet.cloned_mac,
        &base.cloned_mac,
    );
    ch.number::<u32>(ETHERNET, "mtu", &ethernet.mtu, &base.mtu)?;
    ch.flag(
        ETHERNET,
        "auto-negotiate",
        ethernet.auto_negotiate,
        base.auto_negotiate,
    );
    ch.number::<u32>(ETHERNET, "speed", &ethernet.speed, &base.speed)?;
    ch.number::<u32>(
        ETHERNET,
        "wake-on-lan",
        &ethernet.wake_on_lan,
        &base.wake_on_lan,
    )?;
    if ethernet.duplex != base.duplex {
        match ethernet.duplex.as_nm_str() {
            Some(duplex) => ch.set(ETHERNET, "duplex", duplex),
            None => ch.clear(ETHERNET, "duplex"),
        }
    }
    Ok(())
}

/// Whether the 802.1X section belongs in the profile.
fn enterprise_active(
    kind: ConnectionKind,
    wifi: Option<&WifiForm>,
    enterprise: Option<&EnterpriseForm>,
) -> bool {
    match kind {
        ConnectionKind::Wifi => wifi.is_some_and(|wifi| wifi.security.is_enterprise()),
        ConnectionKind::Wired => enterprise.is_some_and(|enterprise| enterprise.enabled),
        ConnectionKind::Vpn | ConnectionKind::Mobile => false,
    }
}

fn mobile_section(mobile: &MobileForm) -> &'static str {
    if mobile.mobile_type == "cdma" {
        "cdma"
    } else {
        "gsm"
    }
}

fn mobile_changes(
    ch: &mut Changes,
    mobile: &MobileForm,
    baseline: Option<&MobileForm>,
) -> Result<(), ValidationError> {
    let base = baseline.cloned().unwrap_or_default();
    let section = mobile_section(mobile);
    let base_section = mobile_section(&base);

    if section != base_section {
        ch.clear(base_section, "");
        ch.set("connection", "type", section);
    }

    if section == "gsm" {
        ch.text(section, "apn", &mobile.apn, &base.apn);
    }
    ch.text(section, "number", &mobile.number, &base.number);
    ch.text(section, "username", &mobile.username, &base.username);

    if mobile.password != base.password && !mobile.password.is_empty() {
        ch.set(section, "password", mobile.password.clone());
        ch.set(section, "password-flags", 0u32);
    }
    Ok(())
}

fn enterprise_changes(ch: &mut Changes, form: &EditorForm, base: &EditorBaseline) {
    let active = enterprise_active(form.kind, form.wifi.as_ref(), form.enterprise.as_ref());
    let was_active = enterprise_active(form.kind, base.wifi.as_ref(), base.enterprise.as_ref());

    if !active {
        if was_active {
            ch.clear(EAP, "");
        }
        return;
    }
    let Some(enterprise) = form.enterprise.as_ref() else {
        return;
    };

    let fresh = !was_active;
    let old = if fresh {
        EnterpriseForm::default()
    } else {
        base.enterprise.clone().unwrap_or_default()
    };

    if fresh || enterprise.method != old.method || enterprise.phase2 != old.phase2 {
        ch.set(EAP, "eap", vec![enterprise.method.as_nm_str().to_string()]);
        match (enterprise.method, enterprise.phase2) {
            (EapMethodChoice::Tls, _) => {
                ch.clear(EAP, "phase2-auth");
                ch.clear(EAP, "phase2-autheap");
            }
            (EapMethodChoice::Ttls, inner @ (Phase2Choice::Md5 | Phase2Choice::Gtc)) => {
                ch.set(EAP, "phase2-autheap", inner.as_nm_str());
                ch.clear(EAP, "phase2-auth");
            }
            (method, inner) => {
                // PEAP has no PAP/CHAP inner methods.
                let inner = if method == EapMethodChoice::Peap
                    && matches!(inner, Phase2Choice::Pap | Phase2Choice::Chap)
                {
                    Phase2Choice::Mschapv2
                } else {
                    inner
                };
                ch.set(EAP, "phase2-auth", inner.as_nm_str());
                ch.clear(EAP, "phase2-autheap");
            }
        }
    }

    ch.text(EAP, "identity", &enterprise.identity, &old.identity);
    ch.text(
        EAP,
        "anonymous-identity",
        &enterprise.anonymous_identity,
        &old.anonymous_identity,
    );
    ch.text(
        EAP,
        "domain-suffix-match",
        &enterprise.domain_suffix_match,
        &old.domain_suffix_match,
    );
    ch.cert(EAP, "ca-cert", &enterprise.ca_cert, &old.ca_cert);
    ch.cert(
        EAP,
        "client-cert",
        &enterprise.client_cert,
        &old.client_cert,
    );
    ch.cert(
        EAP,
        "private-key",
        &enterprise.private_key,
        &old.private_key,
    );
    ch.flag(
        EAP,
        "system-ca-certs",
        enterprise.system_ca_certs,
        old.system_ca_certs,
    );

    if enterprise.method != EapMethodChoice::Tls
        && enterprise.password != old.password
        && !enterprise.password.is_empty()
    {
        ch.set(EAP, "password", enterprise.password.clone());
        ch.set(EAP, "password-flags", 0u32);
    }
    if enterprise.private_key_password != old.private_key_password
        && !enterprise.private_key_password.is_empty()
    {
        ch.set(
            EAP,
            "private-key-password",
            enterprise.private_key_password.clone(),
        );
        ch.set(EAP, "private-key-password-flags", 0u32);
    }
}

fn vpn_changes(
    ch: &mut Changes,
    vpn: &VpnForm,
    baseline: Option<&VpnForm>,
    fresh: bool,
) -> Result<(), ValidationError> {
    let base = baseline.cloned().unwrap_or_default();

    if is_native_wireguard(vpn) {
        ch.number::<u32>(
            "wireguard",
            "listen-port",
            &vpn.wg_listen_port,
            &base.wg_listen_port,
        )?;
        ch.number::<u32>("wireguard", "mtu", &vpn.wg_mtu, &base.wg_mtu)?;
        ch.number::<u32>("wireguard", "fwmark", &vpn.wg_fwmark, &base.wg_fwmark)?;
        ch.flag("wireguard", "peer-routes", vpn.peer_routes, base.peer_routes);
        if vpn.private_key != base.private_key && !vpn.private_key.trim().is_empty() {
            ch.set("wireguard", "private-key", vpn.private_key.trim().to_string());
            ch.set("wireguard", "private-key-flags", 0u32);
        }
        if vpn.peers != base.peers {
            wireguard_peer_changes(ch, &vpn.peers);
        }
        return Ok(());
    }

    let service_changed = fresh || vpn.service_type != base.service_type;
    if service_changed {
        ch.set("vpn", "service-type", vpn.service_type.trim().to_string());
    }
    ch.text("vpn", "user-name", &vpn.user_name, &base.user_name);
    ch.flag("vpn", "persistent", vpn.persistent, base.persistent);

    let openvpn = is_openvpn(vpn);
    let password_changed = vpn.password != base.password && !vpn.password.is_empty();
    let key_password_changed = openvpn
        && vpn.ovpn.key_password != base.ovpn.key_password
        && !vpn.ovpn.key_password.is_empty();
    let mut data = parse_vpn_data(&vpn.data_lines)?;
    if openvpn {
        data.extend(openvpn_data(&vpn.ovpn));
    }
    if !vpn.gateway.trim().is_empty() {
        data.insert(
            vpn_gateway_key(&vpn.service_type).to_string(),
            vpn.gateway.trim().to_string(),
        );
    }
    let flags_added = password_changed && !data.contains_key("password-flags");
    if flags_added {
        data.insert("password-flags".to_string(), "0".to_string());
    }

    let key_flags_added = key_password_changed && !data.contains_key("cert-pass-flags");
    if key_flags_added {
        data.insert("cert-pass-flags".to_string(), "0".to_string());
    }

    let data_dirty = service_changed
        || flags_added
        || key_flags_added
        || vpn.gateway.trim() != base.gateway.trim()
        || vpn.data_lines != base.data_lines
        || (openvpn && openvpn_data(&vpn.ovpn) != openvpn_data(&base.ovpn));
    if data_dirty {
        ch.set("vpn", "data", string_dict_value(data));
    }

    if password_changed || key_password_changed {
        let mut secrets = Vec::new();
        if password_changed {
            secrets.push((
                vpn_password_key(&vpn.service_type).to_string(),
                vpn.password.clone(),
            ));
        }
        if key_password_changed {
            secrets.push(("cert-pass".to_string(), vpn.ovpn.key_password.clone()));
        }
        ch.set("vpn", "secrets", string_dict_value(secrets));
    }
    Ok(())
}

/// Writes `wireguard.peers` as an `aa{sv}` overlay; blank rows are skipped.
fn wireguard_peer_changes(ch: &mut Changes, peers: &[WgPeerForm]) {
    let peers: Vec<HashMap<String, Value<'static>>> = peers
        .iter()
        .filter(|peer| !peer.public_key.trim().is_empty())
        .map(|peer| {
            let mut entry = HashMap::from([(
                "public-key".to_string(),
                Value::from(peer.public_key.trim().to_string()),
            )]);
            if !peer.endpoint.trim().is_empty() {
                entry.insert(
                    "endpoint".to_string(),
                    Value::from(peer.endpoint.trim().to_string()),
                );
            }
            let allowed: Vec<String> = split_list(&peer.allowed_ips)
                .into_iter()
                .map(str::to_string)
                .collect();
            if !allowed.is_empty() {
                entry.insert("allowed-ips".to_string(), Value::from(allowed));
            }
            if !peer.preshared_key.trim().is_empty() {
                entry.insert(
                    "preshared-key".to_string(),
                    Value::from(peer.preshared_key.trim().to_string()),
                );
                entry.insert("preshared-key-flags".to_string(), Value::from(0u32));
            }
            if let Ok(keepalive) = peer.keepalive.trim().parse::<u32>() {
                entry.insert("persistent-keepalive".to_string(), Value::from(keepalive));
            }
            entry
        })
        .collect();

    if peers.is_empty() {
        ch.clear("wireguard", "peers");
    } else {
        ch.set("wireguard", "peers", peers);
    }
}

fn proxy_changes(ch: &mut Changes, proxy: &ProxyForm, base: &ProxyForm) {
    if proxy == base {
        return;
    }
    if proxy.method == ProxyMethodChoice::None {
        ch.clear("proxy", "");
        return;
    }
    ch.set("proxy", "method", proxy.method.as_nm_i32());
    ch.set("proxy", "browser-only", proxy.browser_only);
    ch.put_text("proxy", "pac-url", &proxy.pac_url);
    ch.put_text("proxy", "pac-script", &proxy.pac_script);
}

fn ip_changes(
    ch: &mut Changes,
    section: &'static str,
    current: &IpFamilyForm,
    baseline: Option<&IpFamilyForm>,
    ipv4: bool,
) -> Result<(), ValidationError> {
    if baseline.is_some_and(|base| base == current) {
        return Ok(());
    }

    let addr_err = if ipv4 {
        ValidationError::InvalidIpv4Address
    } else {
        ValidationError::InvalidIpv6Address
    };
    let gateway_err = if ipv4 {
        ValidationError::InvalidIpv4Gateway
    } else {
        ValidationError::InvalidIpv6Gateway
    };
    let dns_err = if ipv4 {
        ValidationError::InvalidIpv4Dns
    } else {
        ValidationError::InvalidIpv6Dns
    };
    let route_err = if ipv4 {
        ValidationError::InvalidIpv4Route
    } else {
        ValidationError::InvalidIpv6Route
    };

    ch.set(section, "method", current.method.as_nm_str());
    ch.set(section, "never-default", current.never_default);
    ch.set(section, "ignore-auto-dns", current.ignore_auto_dns);
    ch.set(section, "ignore-auto-routes", current.ignore_auto_routes);
    ch.set(section, "may-fail", current.may_fail);

    let base = baseline.cloned().unwrap_or_else(|| {
        if ipv4 {
            IpFamilyForm::auto()
        } else {
            IpFamilyForm::ipv6_default()
        }
    });
    ch.text(
        section,
        "dhcp-hostname",
        &current.dhcp_hostname,
        &base.dhcp_hostname,
    );
    ch.flag(
        section,
        "dhcp-send-hostname",
        current.dhcp_send_hostname,
        base.dhcp_send_hostname,
    );
    ch.number::<i32>(
        section,
        "dhcp-timeout",
        &current.dhcp_timeout,
        &base.dhcp_timeout,
    )?;
    if ipv4 {
        ch.text(
            section,
            "dhcp-client-id",
            &current.dhcp_client_id,
            &base.dhcp_client_id,
        );
    } else {
        ch.text(section, "dhcp-duid", &current.dhcp_duid, &base.dhcp_duid);
        ch.choice(
            section,
            "ip6-privacy",
            current.ip6_privacy.as_nm(),
            base.ip6_privacy.as_nm(),
            Some(Ip6PrivacyChoice::Unknown.as_nm()),
        );
        ch.choice(
            section,
            "addr-gen-mode",
            current.addr_gen_mode.as_nm(),
            base.addr_gen_mode.as_nm(),
            None,
        );
    }

    let metric = current.route_metric.trim();
    if metric.is_empty() {
        ch.clear(section, "route-metric");
    } else {
        let metric: i64 = metric
            .parse()
            .map_err(|_| ValidationError::InvalidNumber)?;
        ch.set(section, "route-metric", metric);
    }

    let search = split_list(&current.dns_search);
    if search.is_empty() {
        ch.clear(section, "dns-search");
    } else {
        let domains: Vec<String> = search.into_iter().map(str::to_string).collect();
        ch.set(section, "dns-search", domains);
    }

    let manual = current.method == IpMethodChoice::Manual;
    let dynamic = matches!(current.method, IpMethodChoice::Auto | IpMethodChoice::Dhcp);

    if manual {
        let addresses = parse_addresses(&current.addresses, ipv4).map_err(|_| addr_err.clone())?;
        if addresses.is_empty() {
            return Err(addr_err);
        }
        let address_data: Vec<HashMap<String, Value<'static>>> = addresses
            .into_iter()
            .map(|(address, prefix)| {
                HashMap::from([
                    ("address".to_string(), Value::from(address)),
                    ("prefix".to_string(), Value::from(prefix)),
                ])
            })
            .collect();
        ch.set(section, "address-data", address_data);

        let gateway = current.gateway.trim();
        if !gateway.is_empty() && !is_ip(gateway, ipv4) {
            return Err(gateway_err);
        }
        ch.put_text(section, "gateway", gateway);
    } else {
        ch.clear(section, "address-data");
        ch.clear(section, "gateway");
    }

    if manual || dynamic {
        let servers = split_list(&current.dns);
        if servers.iter().any(|dns| !is_ip(dns, ipv4)) {
            return Err(dns_err);
        }
        if servers.is_empty() {
            ch.clear(section, "dns-data");
        } else {
            let dns_data: Vec<String> = servers.into_iter().map(str::to_string).collect();
            ch.set(section, "dns-data", dns_data);
        }

        let routes = parse_routes(&current.routes, ipv4).map_err(|_| route_err)?;
        if routes.is_empty() {
            ch.clear(section, "route-data");
        } else {
            let route_data: Vec<HashMap<String, Value<'static>>> = routes
                .into_iter()
                .map(|route| {
                    let mut entry = HashMap::from([
                        ("dest".to_string(), Value::from(route.dest)),
                        ("prefix".to_string(), Value::from(route.prefix)),
                    ]);
                    if let Some(next_hop) = route.next_hop {
                        entry.insert("next-hop".to_string(), Value::from(next_hop));
                    }
                    if let Some(metric) = route.metric {
                        entry.insert("metric".to_string(), Value::from(metric));
                    }
                    entry
                })
                .collect();
            ch.set(section, "route-data", route_data);
        }
    } else {
        ch.clear(section, "dns-data");
        ch.clear(section, "route-data");
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Create / patch entry points
// ---------------------------------------------------------------------------

/// Builds a full settings dict for `NetworkManager::add_connection`.
pub fn build_create_settings(
    form: &EditorForm,
) -> Result<HashMap<&'static str, HashMap<&'static str, Value<'static>>>, ValidationError> {
    validate_form(form)?;

    let mut settings = match form.kind {
        ConnectionKind::Wifi => wifi_create_base(form)?,
        ConnectionKind::Wired => {
            let id = form.name.trim();
            if id.is_empty() {
                return Err(ValidationError::EmptyName);
            }
            ConnectionBuilder::new(ETHERNET, id)
                .autoconnect(form.autoconnect)
                .ipv4_auto()
                .ipv6_auto()
                .build()
        }
        ConnectionKind::Vpn => vpn_create_base(form)?,
        ConnectionKind::Mobile => {
            let id = form.name.trim();
            if id.is_empty() {
                return Err(ValidationError::EmptyName);
            }
            let conn_type = form
                .mobile
                .as_ref()
                .map(mobile_section)
                .unwrap_or("gsm");
            ConnectionBuilder::new(conn_type, id)
                .autoconnect(form.autoconnect)
                .ipv4_auto()
                .ipv6_auto()
                .build()
        }
    };

    if let Some(connection) = settings.get_mut("connection") {
        connection.insert(
            "autoconnect-priority",
            Value::from(form.autoconnect_priority),
        );
        if !form.interface_name.trim().is_empty() {
            connection.insert(
                "interface-name",
                Value::from(form.interface_name.trim().to_string()),
            );
        }
    }

    let (sections, _) = collect_changes(form, None)?.finish();
    for (section, entries) in sections {
        settings.entry(section).or_default().extend(entries);
    }
    Ok(settings)
}

fn wifi_create_base(form: &EditorForm) -> Result<Sections, ValidationError> {
    let wifi = form.wifi.as_ref().ok_or(ValidationError::EmptySsid)?;
    let id = if form.name.trim().is_empty() {
        wifi.ssid.as_str()
    } else {
        form.name.trim()
    };

    let mut builder = WifiConnectionBuilder::new(&wifi.ssid).autoconnect(form.autoconnect);
    if wifi.hidden {
        builder = builder.hidden(true);
    }

    let mut settings = builder.ipv4_auto().ipv6_auto().build();
    if let Some(connection) = settings.get_mut("connection") {
        connection.insert("id", Value::from(id.to_string()));
    }
    Ok(settings)
}

/// Minimal generic VPN profile; plugin-specific keys come from `data_lines`.
fn vpn_create_base(form: &EditorForm) -> Result<Sections, ValidationError> {
    let vpn = form.vpn.as_ref().ok_or(ValidationError::EmptyName)?;
    if vpn.service_type.trim().is_empty() {
        return Err(ValidationError::EmptyVpnService);
    }
    if is_native_wireguard(vpn) {
        return Err(ValidationError::UnsupportedVpnCreate);
    }
    if vpn.gateway.trim().is_empty() {
        return Err(ValidationError::EmptyVpnGateway);
    }
    Ok(ConnectionBuilder::new("vpn", form.name.trim())
        .autoconnect(form.autoconnect)
        .ipv4_auto()
        .ipv6_auto()
        .build())
}

/// Builds a merge patch for `update_saved_connection`. Only dirty fields are set.
pub fn build_settings_patch(form: &EditorForm) -> Result<SettingsPatch, ValidationError> {
    validate_form(form)?;

    let baseline = form.baseline.as_ref();
    let mut patch = SettingsPatch::default();

    let name = display_name(form);
    if baseline.is_none_or(|b| b.name != name) {
        patch.id = Some(name);
    }
    if baseline.is_none_or(|b| b.autoconnect != form.autoconnect) {
        patch.autoconnect = Some(form.autoconnect);
    }
    if baseline.is_none_or(|b| b.autoconnect_priority != form.autoconnect_priority) {
        patch.autoconnect_priority = Some(form.autoconnect_priority);
    }
    if baseline.is_none_or(|b| b.interface_name != form.interface_name) {
        let trimmed = form.interface_name.trim();
        patch.interface_name = Some(if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        });
    }

    let (sections, remove) = collect_changes(form, baseline)?.finish();

    let overlay: HashMap<String, HashMap<String, OwnedValue>> = sections
        .into_iter()
        .map(|(section, entries)| {
            let entries = entries
                .into_iter()
                .filter_map(|(key, value)| {
                    OwnedValue::try_from(value)
                        .ok()
                        .map(|value| (key.to_string(), value))
                })
                .collect();
            (section.to_string(), entries)
        })
        .collect();
    if !overlay.is_empty() {
        patch.raw_overlay = Some(overlay);
    }
    patch.remove = remove
        .into_iter()
        .map(|(section, key)| (section.to_string(), key.to_string()))
        .collect();
    Ok(patch)
}

fn display_name(form: &EditorForm) -> String {
    if !form.name.trim().is_empty() {
        return form.name.trim().to_string();
    }
    form.wifi
        .as_ref()
        .map(|w| w.ssid.clone())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

fn split_list(input: &str) -> Vec<&str> {
    input
        .split([',', ' ', ';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_mac(input: &str) -> Result<Vec<u8>, ()> {
    let parts: Vec<&str> = input.trim().split([':', '-']).collect();
    if parts.len() != 6 {
        return Err(());
    }
    parts
        .into_iter()
        .map(|part| {
            if part.len() == 2 && part.chars().all(|c| c.is_ascii_hexdigit()) {
                u8::from_str_radix(part, 16).map_err(|_| ())
            } else {
                Err(())
            }
        })
        .collect()
}

fn format_mac(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

fn parse_vpn_data(input: &str) -> Result<BTreeMap<String, String>, ValidationError> {
    let mut data = BTreeMap::new();
    for line in input.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (key, value) = line
            .split_once('=')
            .ok_or(ValidationError::InvalidVpnData)?;
        let key = key.trim();
        if key.is_empty() {
            return Err(ValidationError::InvalidVpnData);
        }
        data.insert(key.to_string(), value.trim().to_string());
    }
    Ok(data)
}

/// One `addr/prefix` per line (`,` and `;` also separate entries).
fn parse_addresses(input: &str, ipv4: bool) -> Result<Vec<(String, u32)>, ()> {
    input
        .split(['\n', ',', ';'])
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| parse_address_prefix(entry, ipv4))
        .collect()
}

fn parse_address_prefix(input: &str, ipv4: bool) -> Result<(String, u32), ()> {
    let input = input.trim();
    if input.is_empty() {
        return Err(());
    }

    let (addr, prefix) = match input.split_once('/') {
        Some((addr, prefix)) => {
            let prefix = prefix.trim();
            let prefix = match prefix.parse::<u32>() {
                Ok(prefix) => prefix,
                Err(_) if ipv4 => netmask_prefix(prefix)?,
                Err(_) => return Err(()),
            };
            (addr.trim(), prefix)
        }
        None => (input, if ipv4 { 24 } else { 64 }),
    };

    if ipv4 {
        Ipv4Addr::from_str(addr).map_err(|_| ())?;
        if prefix > 32 {
            return Err(());
        }
    } else {
        Ipv6Addr::from_str(addr).map_err(|_| ())?;
        if prefix > 128 {
            return Err(());
        }
    }

    Ok((addr.to_string(), prefix))
}

fn netmask_prefix(mask: &str) -> Result<u32, ()> {
    let bits = u32::from(Ipv4Addr::from_str(mask).map_err(|_| ())?);
    if bits.leading_ones() + bits.trailing_zeros() == 32 {
        Ok(bits.leading_ones())
    } else {
        Err(())
    }
}

struct RouteEntry {
    dest: String,
    prefix: u32,
    next_hop: Option<String>,
    metric: Option<u32>,
}

/// One `dest/prefix[|nexthop][|metric]` per line (`;` also separates entries).
fn parse_routes(input: &str, ipv4: bool) -> Result<Vec<RouteEntry>, ()> {
    input
        .split(['\n', ';'])
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut parts = line.split('|').map(str::trim);
            let (dest, prefix) = parse_address_prefix(parts.next().ok_or(())?, ipv4)?;
            let next_hop = match parts.next().filter(|hop| !hop.is_empty()) {
                Some(hop) if is_ip(hop, ipv4) => Some(hop.to_string()),
                Some(_) => return Err(()),
                None => None,
            };
            let metric = match parts.next().filter(|metric| !metric.is_empty()) {
                Some(metric) => Some(metric.parse::<u32>().map_err(|_| ())?),
                None => None,
            };
            if parts.next().is_some() {
                return Err(());
            }
            Ok(RouteEntry {
                dest,
                prefix,
                next_hop,
                metric,
            })
        })
        .collect()
}

/// Helper used by unit tests: build a patch against an explicit baseline.
#[cfg(test)]
pub fn patch_against_baseline(
    form: &EditorForm,
    baseline: EditorBaseline,
) -> Result<SettingsPatch, ValidationError> {
    let mut form = form.clone();
    form.baseline = Some(baseline);
    build_settings_patch(&form)
}

#[cfg(test)]
mod tests {
    use super::super::form::EditorMode;
    use super::*;

    fn wifi_create_form() -> EditorForm {
        let mut form = EditorForm::create(ConnectionKind::Wifi);
        form.name = "Home".into();
        if let Some(wifi) = form.wifi.as_mut() {
            wifi.ssid = "HomeSSID".into();
            wifi.security = WifiSecurityChoice::WpaPsk;
            wifi.password = "secretpass".into();
        }
        form
    }

    fn edit_form(mut form: EditorForm) -> EditorForm {
        form.mode = EditorMode::Edit {
            uuid: "uuid-1".into(),
        };
        form
    }

    fn overlay_of(patch: &SettingsPatch) -> HashMap<String, HashMap<String, OwnedValue>> {
        patch.raw_overlay.clone().unwrap_or_default()
    }

    fn removes(patch: &SettingsPatch, section: &str, key: &str) -> bool {
        patch.remove.iter().any(|(s, k)| s == section && k == key)
    }

    #[test]
    fn create_wifi_requires_password() {
        let mut form = wifi_create_form();
        form.wifi.as_mut().unwrap().password.clear();
        assert_eq!(
            validate_form(&form),
            Err(ValidationError::PasswordRequired)
        );
    }

    #[test]
    fn create_wifi_settings_contains_ssid_and_psk() {
        let form = wifi_create_form();
        let settings = build_create_settings(&form).unwrap();
        assert_eq!(
            settings
                .get("connection")
                .and_then(|c| c.get("type"))
                .map(|v| format!("{v:?}")),
            Some(format!("{:?}", Value::from("802-11-wireless")))
        );
        assert!(settings.get("802-11-wireless").is_some());
        assert!(
            settings
                .get("802-11-wireless-security")
                .and_then(|s| s.get("psk"))
                .is_some()
        );
    }

    #[test]
    fn create_wifi_wep_writes_key_and_none_key_mgmt() {
        let mut form = wifi_create_form();
        let wifi = form.wifi.as_mut().unwrap();
        wifi.security = WifiSecurityChoice::Wep;
        wifi.password = "abcde".into();
        let settings = build_create_settings(&form).unwrap();
        let security = settings.get("802-11-wireless-security").unwrap();
        assert_eq!(security.get("key-mgmt"), Some(&Value::from("none")));
        assert_eq!(security.get("auth-alg"), Some(&Value::from("open")));
        assert_eq!(security.get("wep-key0"), Some(&Value::from("abcde")));
        assert!(!security.contains_key("psk"));
    }

    #[test]
    fn create_wifi_eap_writes_8021x_section() {
        let mut form = wifi_create_form();
        form.wifi.as_mut().unwrap().security = WifiSecurityChoice::WpaEap;
        form.wifi.as_mut().unwrap().password.clear();
        let enterprise = form.enterprise.as_mut().unwrap();
        enterprise.method = EapMethodChoice::Ttls;
        enterprise.phase2 = Phase2Choice::Pap;
        enterprise.identity = "alice".into();
        enterprise.password = "hunter2".into();
        enterprise.ca_cert = "/etc/ssl/ca.pem".into();

        let settings = build_create_settings(&form).unwrap();
        let security = settings.get("802-11-wireless-security").unwrap();
        assert_eq!(security.get("key-mgmt"), Some(&Value::from("wpa-eap")));

        let eap = settings.get("802-1x").unwrap();
        assert_eq!(eap.get("identity"), Some(&Value::from("alice")));
        assert_eq!(eap.get("phase2-auth"), Some(&Value::from("pap")));
        assert_eq!(eap.get("password"), Some(&Value::from("hunter2")));
        assert_eq!(
            eap.get("ca-cert"),
            Some(&Value::from(b"file:///etc/ssl/ca.pem\0".to_vec()))
        );
        assert!(eap.contains_key("eap"));
    }

    #[test]
    fn create_wired_multi_address_and_routes() {
        let mut form = EditorForm::create(ConnectionKind::Wired);
        form.name = "Office".into();
        form.ipv4.method = IpMethodChoice::Manual;
        form.ipv4.addresses = "192.168.1.10/24\n10.0.0.5/255.255.255.0".into();
        form.ipv4.gateway = "192.168.1.1".into();
        form.ipv4.routes = "172.16.0.0/16|192.168.1.254|100\n10.1.0.0/16".into();
        let settings = build_create_settings(&form).unwrap();
        let ipv4 = settings.get("ipv4").unwrap();
        let Some(Value::Array(addresses)) = ipv4.get("address-data") else {
            panic!("address-data missing");
        };
        assert_eq!(addresses.len(), 2);
        let Some(Value::Array(routes)) = ipv4.get("route-data") else {
            panic!("route-data missing");
        };
        assert_eq!(routes.len(), 2);
    }

    #[test]
    fn create_vpn_requires_service_and_gateway() {
        let mut form = EditorForm::create(ConnectionKind::Vpn);
        form.name = "Work".into();
        assert_eq!(
            build_create_settings(&form).unwrap_err(),
            ValidationError::EmptyVpnService
        );
        form.vpn.as_mut().unwrap().service_type = "org.freedesktop.NetworkManager.openvpn".into();
        assert_eq!(
            build_create_settings(&form).unwrap_err(),
            ValidationError::EmptyVpnGateway
        );
        let vpn = form.vpn.as_mut().unwrap();
        vpn.gateway = "vpn.example.com".into();
        vpn.data_lines = "connection-type=password".into();
        vpn.password = "pw".into();
        let settings = build_create_settings(&form).unwrap();
        let vpn = settings.get("vpn").unwrap();
        assert!(vpn.contains_key("data"));
        assert!(vpn.contains_key("secrets"));
        assert!(vpn.contains_key("service-type"));
    }

    #[test]
    fn edit_patch_omits_unchanged_password() {
        let mut form = edit_form(wifi_create_form());
        // Loaded PSK in form + baseline: saving without edits must not rewrite it.
        let baseline = form.baseline_from_self();
        form.autoconnect = false;
        let patch = patch_against_baseline(&form, baseline).unwrap();
        assert_eq!(patch.autoconnect, Some(false));
        assert!(patch.id.is_none());
        let overlay = overlay_of(&patch);
        assert!(
            !overlay.contains_key("802-11-wireless-security"),
            "unchanged password must not rewrite security secrets"
        );
    }

    #[test]
    fn edit_patch_omits_blank_unloaded_password() {
        let mut form = edit_form(wifi_create_form());
        form.wifi.as_mut().unwrap().password.clear();
        let baseline = form.baseline_from_self();
        form.autoconnect = false;
        let patch = patch_against_baseline(&form, baseline).unwrap();
        let overlay = overlay_of(&patch);
        assert!(
            !overlay.contains_key("802-11-wireless-security"),
            "blank unloaded password must not rewrite security secrets"
        );
    }

    #[test]
    fn edit_patch_writes_changed_nonempty_password_only() {
        let mut form = edit_form(wifi_create_form());
        let baseline = form.baseline_from_self();
        form.wifi.as_mut().unwrap().password = "newsecret".into();
        let patch = patch_against_baseline(&form, baseline.clone()).unwrap();
        let security = overlay_of(&patch)
            .remove("802-11-wireless-security")
            .expect("security overlay");
        assert!(security.contains_key("psk"));
        assert!(!security.contains_key("key-mgmt"));

        form.wifi.as_mut().unwrap().password.clear();
        let patch = patch_against_baseline(&form, baseline).unwrap();
        assert!(!overlay_of(&patch).contains_key("802-11-wireless-security"));
    }

    #[test]
    fn edit_patch_preserves_unedited_ip() {
        let mut form = edit_form(wifi_create_form());
        form.ipv4.method = IpMethodChoice::Manual;
        form.ipv4.addresses = "192.168.1.10/24".into();
        form.ipv4.gateway = "192.168.1.1".into();
        form.ipv4.dns = "1.1.1.1".into();
        let baseline = form.baseline_from_self();
        form.name = "Renamed".into();
        let patch = patch_against_baseline(&form, baseline).unwrap();
        assert_eq!(patch.id.as_deref(), Some("Renamed"));
        let overlay = overlay_of(&patch);
        assert!(
            !overlay.contains_key("ipv4"),
            "unchanged IPv4 must not appear in overlay"
        );
        assert!(
            !overlay.contains_key("ipv6"),
            "unchanged IPv6 must not appear in overlay"
        );
    }

    #[test]
    fn switching_ipv4_to_auto_removes_static_keys() {
        let mut form = edit_form(wifi_create_form());
        form.ipv4.method = IpMethodChoice::Manual;
        form.ipv4.addresses = "192.168.1.10/24".into();
        form.ipv4.gateway = "192.168.1.1".into();
        let baseline = form.baseline_from_self();
        form.ipv4 = IpFamilyForm::auto();
        let patch = patch_against_baseline(&form, baseline).unwrap();
        assert!(removes(&patch, "ipv4", "address-data"));
        assert!(removes(&patch, "ipv4", "gateway"));
        let method = patch
            .raw_overlay
            .as_ref()
            .and_then(|o| o.get("ipv4"))
            .and_then(|m| m.get("method"))
            .cloned();
        assert!(method.is_some());
    }

    #[test]
    fn manual_ip_keeps_dns_data_in_overlay() {
        let mut form = edit_form(wifi_create_form());
        let baseline = form.baseline_from_self();
        form.ipv4.method = IpMethodChoice::Manual;
        form.ipv4.addresses = "192.168.1.10/24\n192.168.2.10/24".into();
        form.ipv4.dns = "1.1.1.1, 8.8.8.8".into();
        form.ipv4.ignore_auto_routes = true;
        form.ipv4.may_fail = false;
        form.ipv4.route_metric = "200".into();
        let patch = patch_against_baseline(&form, baseline).unwrap();
        let ipv4 = overlay_of(&patch).remove("ipv4").expect("ipv4 overlay");
        for key in [
            "address-data",
            "dns-data",
            "ignore-auto-routes",
            "may-fail",
            "route-metric",
        ] {
            assert!(ipv4.contains_key(key), "missing {key}");
        }
        assert!(!removes(&patch, "ipv4", "dns-data"));
        assert!(!removes(&patch, "ipv4", "address-data"));
    }

    #[test]
    fn connection_extras_are_dirty_only() {
        let mut form = edit_form(wifi_create_form());
        let baseline = form.baseline_from_self();
        form.all_users = false;
        form.metered = MeteredChoice::Yes;
        form.zone = "work".into();
        form.secondaries = "uuid-a, uuid-b".into();
        let patch = patch_against_baseline(&form, baseline.clone()).unwrap();
        let connection = overlay_of(&patch)
            .remove("connection")
            .expect("connection overlay");
        for key in ["permissions", "metered", "zone", "secondaries"] {
            assert!(connection.contains_key(key), "missing {key}");
        }

        let mut restored = form.clone();
        restored.all_users = true;
        restored.zone.clear();
        restored.secondaries.clear();
        let patch =
            patch_against_baseline(&restored, form.baseline_from_self()).unwrap();
        assert!(removes(&patch, "connection", "permissions"));
        assert!(removes(&patch, "connection", "zone"));
        assert!(removes(&patch, "connection", "secondaries"));
    }

    #[test]
    fn leaving_wifi_enterprise_removes_8021x() {
        let mut form = edit_form(wifi_create_form());
        form.wifi.as_mut().unwrap().security = WifiSecurityChoice::WpaEap;
        form.wifi.as_mut().unwrap().password.clear();
        form.enterprise.as_mut().unwrap().enabled = true;
        let baseline = form.baseline_from_self();
        form.wifi.as_mut().unwrap().security = WifiSecurityChoice::Sae;
        form.wifi.as_mut().unwrap().password = "secretpass".into();
        let patch = patch_against_baseline(&form, baseline).unwrap();
        assert!(removes(&patch, "802-1x", ""));
        let security = overlay_of(&patch)
            .remove("802-11-wireless-security")
            .expect("security overlay");
        assert_eq!(&**security.get("key-mgmt").unwrap(), &Value::from("sae"));
        assert!(security.contains_key("psk"));
    }

    #[test]
    fn ethernet_and_proxy_patch() {
        let mut form = edit_form(EditorForm::create(ConnectionKind::Wired));
        form.name = "Dock".into();
        let baseline = form.baseline_from_self();
        let ethernet = form.ethernet.as_mut().unwrap();
        ethernet.mac_address = "aa:bb:cc:dd:ee:ff".into();
        ethernet.mtu = "1400".into();
        ethernet.duplex = DuplexChoice::Full;
        form.proxy.method = ProxyMethodChoice::Auto;
        form.proxy.pac_url = "http://proxy/pac".into();
        let patch = patch_against_baseline(&form, baseline.clone()).unwrap();
        let overlay = overlay_of(&patch);
        let eth = overlay.get("802-3-ethernet").expect("ethernet overlay");
        assert!(eth.contains_key("mac-address"));
        assert!(eth.contains_key("mtu"));
        assert!(eth.contains_key("duplex"));
        let proxy = overlay.get("proxy").expect("proxy overlay");
        assert!(proxy.contains_key("method"));
        assert!(proxy.contains_key("pac-url"));

        let mut cleared = form.clone();
        cleared.proxy = ProxyForm::default();
        let patch = patch_against_baseline(&cleared, form.baseline_from_self()).unwrap();
        assert!(removes(&patch, "proxy", ""));
    }

    #[test]
    fn vpn_edit_patch_writes_data_and_secret() {
        let mut form = edit_form(EditorForm::create(ConnectionKind::Vpn));
        form.name = "Work".into();
        let vpn = form.vpn.as_mut().unwrap();
        vpn.service_type = "org.freedesktop.NetworkManager.openvpn".into();
        vpn.gateway = "old.example.com".into();
        let baseline = form.baseline_from_self();

        let vpn = form.vpn.as_mut().unwrap();
        vpn.gateway = "new.example.com".into();
        vpn.user_name = "alice".into();
        vpn.password = "pw".into();
        let patch = patch_against_baseline(&form, baseline).unwrap();
        let vpn = overlay_of(&patch).remove("vpn").expect("vpn overlay");
        assert!(vpn.contains_key("data"));
        assert!(vpn.contains_key("secrets"));
        assert!(vpn.contains_key("user-name"));
        assert!(!vpn.contains_key("service-type"));
    }

    #[test]
    fn invalid_manual_address_fails_validation() {
        let mut form = wifi_create_form();
        form.ipv4.method = IpMethodChoice::Manual;
        form.ipv4.addresses = "not-an-ip".into();
        assert_eq!(
            validate_form(&form),
            Err(ValidationError::InvalidIpv4Address)
        );
    }

    #[test]
    fn invalid_second_address_and_route_fail_validation() {
        let mut form = wifi_create_form();
        form.ipv4.method = IpMethodChoice::Manual;
        form.ipv4.addresses = "192.168.1.10/24\n999.1.1.1/24".into();
        assert_eq!(
            validate_form(&form),
            Err(ValidationError::InvalidIpv4Address)
        );
        form.ipv4.addresses = "192.168.1.10/24".into();
        form.ipv4.routes = "10.0.0.0/8|not-a-hop".into();
        assert_eq!(validate_form(&form), Err(ValidationError::InvalidIpv4Route));
    }

    #[test]
    fn invalid_mtu_and_mac_fail_validation() {
        let mut form = EditorForm::create(ConnectionKind::Wired);
        form.name = "Dock".into();
        form.ethernet.as_mut().unwrap().mtu = "big".into();
        assert_eq!(validate_form(&form), Err(ValidationError::InvalidNumber));
        form.ethernet.as_mut().unwrap().mtu.clear();
        form.ethernet.as_mut().unwrap().mac_address = "zz:zz".into();
        assert_eq!(validate_form(&form), Err(ValidationError::InvalidMac));
    }

    #[test]
    fn wired_create_requires_name() {
        let form = EditorForm::create(ConnectionKind::Wired);
        assert_eq!(validate_form(&form), Err(ValidationError::EmptyName));
    }

    #[test]
    fn parse_helpers_accept_documented_formats() {
        assert_eq!(
            parse_addresses("10.0.0.1/24\n10.0.0.2", true).unwrap(),
            vec![("10.0.0.1".to_string(), 24), ("10.0.0.2".to_string(), 24)]
        );
        assert_eq!(
            parse_address_prefix("10.0.0.1/255.255.0.0", true).unwrap().1,
            16
        );
        let routes = parse_routes("10.1.0.0/16|10.0.0.1|50\n10.2.0.0/16||5", true).unwrap();
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].next_hop.as_deref(), Some("10.0.0.1"));
        assert_eq!(routes[0].metric, Some(50));
        assert_eq!(routes[1].next_hop, None);
        assert_eq!(routes[1].metric, Some(5));
    }

    fn secrets(section: &str, key: &str, value: Value<'static>) -> Raw {
        HashMap::from([(
            section.to_string(),
            HashMap::from([(key.to_string(), OwnedValue::try_from(value).unwrap())]),
        )])
    }

    #[test]
    fn secret_extractors_read_expected_keys() {
        assert_eq!(
            wifi_psk_from_secrets(&secrets(WIFI_SEC, "psk", Value::from("psk1"))),
            Some("psk1".to_string())
        );
        assert_eq!(
            wifi_psk_from_secrets(&secrets(WIFI_SEC, "wep-key0", Value::from("wep1"))),
            Some("wep1".to_string())
        );
        assert_eq!(
            enterprise_password_from_secrets(&secrets(EAP, "password", Value::from("eap1"))),
            Some("eap1".to_string())
        );
        let vpn = secrets(
            "vpn",
            "secrets",
            string_dict_value([("password".to_string(), "vpn1".to_string())]),
        );
        assert_eq!(vpn_password_from_secrets(&vpn), Some("vpn1".to_string()));
    }

    #[test]
    fn enrich_fills_enterprise_vpn_proxy_and_ethernet() {
        let mut raw: Raw = HashMap::new();
        let mut put = |section: &str, key: &str, value: Value<'static>| {
            raw.entry(section.to_string())
                .or_default()
                .insert(key.to_string(), OwnedValue::try_from(value).unwrap());
        };
        put("802-1x", "eap", Value::from(vec!["ttls".to_string()]));
        put("802-1x", "identity", Value::from("alice"));
        put("802-1x", "phase2-autheap", Value::from("gtc"));
        put(
            "802-1x",
            "ca-cert",
            Value::from(b"file:///etc/ca.pem\0".to_vec()),
        );
        put("proxy", "method", Value::from(1i32));
        put("proxy", "pac-url", Value::from("http://pac"));
        put(
            "vpn",
            "data",
            string_dict_value([
                ("remote".to_string(), "vpn.example.com".to_string()),
                ("ca".to_string(), "/etc/ca".to_string()),
            ]),
        );
        put(
            "802-3-ethernet",
            "mac-address",
            Value::from(vec![0xaau8, 0xbb, 0xcc, 0xdd, 0xee, 0xff]),
        );
        put("802-3-ethernet", "mtu", Value::from(1400u32));
        put("ipv4", "may-fail", Value::from(false));
        put("ipv4", "route-metric", Value::from(300i64));

        let mut form = EditorForm::create(ConnectionKind::Wired);
        form.vpn = Some(VpnForm {
            service_type: "org.freedesktop.NetworkManager.openvpn".into(),
            ..VpnForm::default()
        });
        enrich_from_raw_settings(&mut form, &raw);

        let enterprise = form.enterprise.as_ref().unwrap();
        assert!(enterprise.enabled);
        assert_eq!(enterprise.method, EapMethodChoice::Ttls);
        assert_eq!(enterprise.phase2, Phase2Choice::Gtc);
        assert_eq!(enterprise.identity, "alice");
        assert_eq!(enterprise.ca_cert, "/etc/ca.pem");

        assert_eq!(form.proxy.method, ProxyMethodChoice::Auto);
        assert_eq!(form.proxy.pac_url, "http://pac");

        let vpn = form.vpn.as_ref().unwrap();
        assert_eq!(vpn.gateway, "vpn.example.com");
        assert_eq!(vpn.ovpn.ca, "/etc/ca");
        assert!(vpn.data_lines.is_empty());

        let ethernet = form.ethernet.as_ref().unwrap();
        assert_eq!(ethernet.mac_address, "AA:BB:CC:DD:EE:FF");
        assert_eq!(ethernet.mtu, "1400");

        assert!(!form.ipv4.may_fail);
        assert_eq!(form.ipv4.route_metric, "300");
        assert_eq!(form.baseline.as_ref().unwrap().proxy, form.proxy);
    }
}
