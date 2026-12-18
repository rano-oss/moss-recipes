// Copyright 2026 System76 <info@system76.com>

/// Whether the editor is creating a new profile or editing an existing one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorMode {
    Create,
    Edit { uuid: String },
}

/// NetworkManager connection type handled by this editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionKind {
    Wifi,
    Wired,
    Vpn,
    Mobile,
}

/// Nested advanced panel inside the connection editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditorPanel {
    #[default]
    Main,
    Hardware,
    IpAdvanced,
    Security,
    ProxySharing,
}

impl EditorPanel {
    pub fn title(self) -> String {
        match self {
            Self::Main => String::new(),
            Self::Hardware => fl!("connection-editor", "advanced-hardware"),
            Self::IpAdvanced => fl!("connection-editor", "advanced-ip"),
            Self::Security => fl!("connection-editor", "advanced-security"),
            Self::ProxySharing => fl!("connection-editor", "advanced-proxy"),
        }
    }
}

/// Wi-Fi security options (nm-connection-editor parity subset).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WifiSecurityChoice {
    Open,
    Wep,
    #[default]
    WpaPsk,
    Sae,
    WpaEap,
}

impl WifiSecurityChoice {
    pub const ALL: [Self; 5] = [
        Self::Open,
        Self::Wep,
        Self::WpaPsk,
        Self::Sae,
        Self::WpaEap,
    ];

    pub fn index(self) -> Option<usize> {
        Self::ALL.iter().position(|item| *item == self)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }

    pub fn requires_psk(self) -> bool {
        matches!(self, Self::Wep | Self::WpaPsk | Self::Sae)
    }

    pub fn is_enterprise(self) -> bool {
        matches!(self, Self::WpaEap)
    }
}

/// Wi-Fi operating mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WifiModeChoice {
    #[default]
    Infrastructure,
    Adhoc,
    Ap,
}

impl WifiModeChoice {
    pub const ALL: [Self; 3] = [Self::Infrastructure, Self::Adhoc, Self::Ap];

    pub fn as_nm_str(self) -> &'static str {
        match self {
            Self::Infrastructure => "infrastructure",
            Self::Adhoc => "adhoc",
            Self::Ap => "ap",
        }
    }

    pub fn from_nm(value: Option<&str>) -> Self {
        match value {
            Some("adhoc") => Self::Adhoc,
            Some("ap") => Self::Ap,
            _ => Self::Infrastructure,
        }
    }

    pub fn index(self) -> Option<usize> {
        Self::ALL.iter().position(|item| *item == self)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }
}

/// Wi-Fi band restriction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WifiBandChoice {
    #[default]
    Automatic,
    Bg,
    A,
}

impl WifiBandChoice {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::Bg, Self::A];

    pub fn as_nm_str(self) -> Option<&'static str> {
        match self {
            Self::Automatic => None,
            Self::Bg => Some("bg"),
            Self::A => Some("a"),
        }
    }

    pub fn from_nm(value: Option<&str>) -> Self {
        match value {
            Some("bg") => Self::Bg,
            Some("a") => Self::A,
            _ => Self::Automatic,
        }
    }

    pub fn index(self) -> Option<usize> {
        Self::ALL.iter().position(|item| *item == self)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }
}

/// MAC address randomization policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MacRandomizationChoice {
    #[default]
    Default,
    Never,
    Always,
}

impl MacRandomizationChoice {
    pub const ALL: [Self; 3] = [Self::Default, Self::Never, Self::Always];

    pub fn as_nm_u32(self) -> u32 {
        match self {
            Self::Default => 0,
            Self::Never => 1,
            Self::Always => 2,
        }
    }

    pub fn from_nm(value: Option<u32>) -> Self {
        match value {
            Some(1) => Self::Never,
            Some(2) => Self::Always,
            _ => Self::Default,
        }
    }

    pub fn index(self) -> Option<usize> {
        Self::ALL.iter().position(|item| *item == self)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }
}

/// Connection.metered tri-state (unknown / yes / no).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MeteredChoice {
    #[default]
    Unknown,
    Yes,
    No,
}

impl MeteredChoice {
    pub const ALL: [Self; 3] = [Self::Unknown, Self::Yes, Self::No];

    pub fn as_nm_i32(self) -> i32 {
        match self {
            Self::Unknown => 0,
            Self::Yes => 1,
            Self::No => 2,
        }
    }

    pub fn from_nm(value: Option<i32>) -> Self {
        match value {
            Some(1) | Some(3) => Self::Yes,
            Some(2) | Some(4) => Self::No,
            _ => Self::Unknown,
        }
    }

    pub fn index(self) -> Option<usize> {
        Self::ALL.iter().position(|item| *item == self)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }
}

/// IP configuration method shown in the form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IpMethodChoice {
    Auto,
    Dhcp,
    Manual,
    LinkLocal,
    Shared,
    Disabled,
    /// IPv6-only: leave the family alone (`ignore`).
    Ignore,
}

impl IpMethodChoice {
    pub fn ipv4_options() -> &'static [Self] {
        &[
            Self::Auto,
            Self::Manual,
            Self::LinkLocal,
            Self::Shared,
            Self::Disabled,
        ]
    }

    pub fn ipv6_options() -> &'static [Self] {
        &[
            Self::Auto,
            Self::Dhcp,
            Self::Manual,
            Self::LinkLocal,
            Self::Shared,
            Self::Disabled,
            Self::Ignore,
        ]
    }

    pub fn as_nm_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dhcp => "dhcp",
            Self::Manual => "manual",
            Self::LinkLocal => "link-local",
            Self::Shared => "shared",
            Self::Disabled => "disabled",
            Self::Ignore => "ignore",
        }
    }

    pub fn from_nm(method: &nmrs::models::IpMethod) -> Self {
        match method {
            nmrs::models::IpMethod::Auto => Self::Auto,
            nmrs::models::IpMethod::Dhcp => Self::Dhcp,
            nmrs::models::IpMethod::Manual => Self::Manual,
            nmrs::models::IpMethod::LinkLocal => Self::LinkLocal,
            nmrs::models::IpMethod::Shared => Self::Shared,
            nmrs::models::IpMethod::Disabled => Self::Disabled,
            nmrs::models::IpMethod::Ignore => Self::Ignore,
            nmrs::models::IpMethod::Other(_) | _ => Self::Auto,
        }
    }
}

/// Proxy method for the NM `proxy` section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProxyMethodChoice {
    #[default]
    None,
    Auto,
    Manual,
}

impl ProxyMethodChoice {
    pub const ALL: [Self; 3] = [Self::None, Self::Auto, Self::Manual];

    pub fn as_nm_i32(self) -> i32 {
        match self {
            Self::None => 0,
            Self::Auto => 1,
            Self::Manual => 2,
        }
    }

    pub fn from_nm(value: Option<i32>) -> Self {
        match value {
            Some(1) => Self::Auto,
            Some(2) => Self::Manual,
            _ => Self::None,
        }
    }

    pub fn index(self) -> Option<usize> {
        Self::ALL.iter().position(|item| *item == self)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }
}

/// EAP outer method.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EapMethodChoice {
    #[default]
    Peap,
    Ttls,
    Tls,
}

impl EapMethodChoice {
    pub const ALL: [Self; 3] = [Self::Peap, Self::Ttls, Self::Tls];

    pub fn as_nm_str(self) -> &'static str {
        match self {
            Self::Peap => "peap",
            Self::Ttls => "ttls",
            Self::Tls => "tls",
        }
    }

    pub fn from_nm(value: Option<&str>) -> Self {
        match value {
            Some("ttls") => Self::Ttls,
            Some("tls") => Self::Tls,
            _ => Self::Peap,
        }
    }

    pub fn index(self) -> Option<usize> {
        Self::ALL.iter().position(|item| *item == self)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }
}

/// EAP phase-2 / inner auth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase2Choice {
    #[default]
    Mschapv2,
    Pap,
    Chap,
    Md5,
    Gtc,
}

impl Phase2Choice {
    pub const ALL: [Self; 5] = [
        Self::Mschapv2,
        Self::Pap,
        Self::Chap,
        Self::Md5,
        Self::Gtc,
    ];

    pub fn as_nm_str(self) -> &'static str {
        match self {
            Self::Mschapv2 => "mschapv2",
            Self::Pap => "pap",
            Self::Chap => "chap",
            Self::Md5 => "md5",
            Self::Gtc => "gtc",
        }
    }

    pub fn from_nm(value: Option<&str>) -> Self {
        match value {
            Some("pap") => Self::Pap,
            Some("chap") => Self::Chap,
            Some("md5") => Self::Md5,
            Some("gtc") => Self::Gtc,
            _ => Self::Mschapv2,
        }
    }

    pub fn index(self) -> Option<usize> {
        Self::ALL.iter().position(|item| *item == self)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }
}

/// Ethernet duplex.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DuplexChoice {
    #[default]
    Automatic,
    Full,
    Half,
}

impl DuplexChoice {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::Full, Self::Half];

    pub fn as_nm_str(self) -> Option<&'static str> {
        match self {
            Self::Automatic => None,
            Self::Full => Some("full"),
            Self::Half => Some("half"),
        }
    }

    pub fn from_nm(value: Option<&str>) -> Self {
        match value {
            Some("full") => Self::Full,
            Some("half") => Self::Half,
            _ => Self::Automatic,
        }
    }

    pub fn index(self) -> Option<usize> {
        Self::ALL.iter().position(|item| *item == self)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }
}

/// Declares a dropdown enum backed by an NM numeric/string value.
macro_rules! nm_choice {
    (
        $(#[$meta:meta])*
        $name:ident($ty:ty, $arg:ty) default $default:ident {
            $($variant:ident = $val:literal),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name {
            $($variant),+
        }

        impl Default for $name {
            fn default() -> Self {
                Self::$default
            }
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            pub fn as_nm(self) -> $ty {
                match self {
                    $(Self::$variant => $val),+
                }
            }

            pub fn from_nm(value: Option<$arg>) -> Self {
                match value {
                    $(Some($val) => Self::$variant,)+
                    _ => Self::$default,
                }
            }

            pub fn index(self) -> Option<usize> {
                Self::ALL.iter().position(|item| *item == self)
            }

            pub fn from_index(index: usize) -> Self {
                Self::ALL.get(index).copied().unwrap_or_default()
            }
        }
    };
}

nm_choice! {
    /// `connection.mdns` / `connection.llmnr`.
    ResolveModeChoice(i32, i32) default Default {
        Default = -1,
        No = 0,
        Resolve = 1,
        Report = 2,
    }
}

nm_choice! {
    /// `connection.dns-over-tls`.
    DnsOverTlsChoice(i32, i32) default Default {
        Default = -1,
        No = 0,
        Opportunistic = 1,
        Yes = 2,
    }
}

nm_choice! {
    /// `connection.lldp`.
    LldpChoice(i32, i32) default Default {
        Default = -1,
        Disable = 0,
        EnableRx = 1,
    }
}

nm_choice! {
    /// `802-11-wireless.powersave`.
    PowersaveChoice(u32, u32) default Default {
        Default = 0,
        Ignore = 1,
        Disable = 2,
        Enable = 3,
    }
}

nm_choice! {
    /// `ipv6.ip6-privacy`.
    Ip6PrivacyChoice(i32, i32) default Unknown {
        Unknown = -1,
        Disabled = 0,
        PreferPublic = 1,
        PreferTemp = 2,
    }
}

nm_choice! {
    /// `ipv6.addr-gen-mode`.
    AddrGenModeChoice(i32, i32) default StablePrivacy {
        Eui64 = 0,
        StablePrivacy = 1,
        DefaultOrEui64 = 2,
        Default = 3,
    }
}

nm_choice! {
    /// OpenVPN `connection-type`.
    OvpnConnectionType(&'static str, &str) default Password {
        Password = "password",
        Tls = "tls",
        PasswordTls = "password-tls",
        StaticKey = "static-key",
    }
}

nm_choice! {
    /// OpenVPN `proxy-type`; `None` leaves the key out.
    OvpnProxyType(&'static str, &str) default None {
        None = "",
        Http = "http",
        Socks = "socks",
    }
}

/// File-chooser destination inside the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowseTarget {
    EapCa,
    EapClient,
    EapKey,
    OvpnCa,
    OvpnCert,
    OvpnKey,
    OvpnTlsAuth,
    OvpnTlsCrypt,
}

/// One address family (IPv4 or IPv6) in the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IpFamilyForm {
    pub method: IpMethodChoice,
    /// One `address/prefix` per line (or comma-separated).
    pub addresses: String,
    pub gateway: String,
    /// Comma- or space-separated DNS servers.
    pub dns: String,
    /// Comma- or space-separated DNS search domains.
    pub dns_search: String,
    /// One route per line: `dest/prefix[|nexthop][|metric]`.
    pub routes: String,
    pub never_default: bool,
    pub ignore_auto_dns: bool,
    pub ignore_auto_routes: bool,
    pub may_fail: bool,
    pub route_metric: String,
    pub dhcp_hostname: String,
    pub dhcp_send_hostname: bool,
    pub dhcp_timeout: String,
    /// IPv4 only.
    pub dhcp_client_id: String,
    /// IPv6 only.
    pub dhcp_duid: String,
    /// IPv6 only.
    pub ip6_privacy: Ip6PrivacyChoice,
    /// IPv6 only.
    pub addr_gen_mode: AddrGenModeChoice,
}

impl IpFamilyForm {
    pub fn auto() -> Self {
        Self {
            method: IpMethodChoice::Auto,
            addresses: String::new(),
            gateway: String::new(),
            dns: String::new(),
            dns_search: String::new(),
            routes: String::new(),
            never_default: false,
            ignore_auto_dns: false,
            ignore_auto_routes: false,
            may_fail: true,
            route_metric: String::new(),
            dhcp_hostname: String::new(),
            dhcp_send_hostname: true,
            dhcp_timeout: String::new(),
            dhcp_client_id: String::new(),
            dhcp_duid: String::new(),
            ip6_privacy: Ip6PrivacyChoice::default(),
            addr_gen_mode: AddrGenModeChoice::default(),
        }
    }

    pub fn ipv6_default() -> Self {
        Self {
            method: IpMethodChoice::Auto,
            ..Self::auto()
        }
    }
}

/// Shared 802.1X / WPA-Enterprise fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnterpriseForm {
    pub enabled: bool,
    pub method: EapMethodChoice,
    pub phase2: Phase2Choice,
    pub identity: String,
    pub anonymous_identity: String,
    pub password: String,
    pub password_hidden: bool,
    pub domain_suffix_match: String,
    pub ca_cert: String,
    pub client_cert: String,
    pub private_key: String,
    pub private_key_password: String,
    pub private_key_password_hidden: bool,
    pub system_ca_certs: bool,
}

impl Default for EnterpriseForm {
    fn default() -> Self {
        Self {
            enabled: false,
            method: EapMethodChoice::Peap,
            phase2: Phase2Choice::Mschapv2,
            identity: String::new(),
            anonymous_identity: String::new(),
            password: String::new(),
            password_hidden: true,
            domain_suffix_match: String::new(),
            ca_cert: String::new(),
            client_cert: String::new(),
            private_key: String::new(),
            private_key_password: String::new(),
            private_key_password_hidden: true,
            system_ca_certs: false,
        }
    }
}

/// Wi-Fi-specific fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiForm {
    pub ssid: String,
    pub security: WifiSecurityChoice,
    /// Empty on edit means leave the stored secret unchanged when the baseline
    /// password was also empty (secret could not be loaded).
    pub password: String,
    pub password_hidden: bool,
    pub hidden: bool,
    pub bssid: String,
    pub mode: WifiModeChoice,
    pub band: WifiBandChoice,
    pub channel: String,
    pub mac_address: String,
    pub cloned_mac: String,
    pub mac_randomization: MacRandomizationChoice,
    pub mtu: String,
    pub powersave: PowersaveChoice,
    /// `wake-on-wlan` bitmask as text; empty leaves the NM default.
    pub wake_on_wlan: String,
}

impl Default for WifiForm {
    fn default() -> Self {
        Self {
            ssid: String::new(),
            security: WifiSecurityChoice::WpaPsk,
            password: String::new(),
            password_hidden: true,
            hidden: false,
            bssid: String::new(),
            mode: WifiModeChoice::Infrastructure,
            band: WifiBandChoice::Automatic,
            channel: String::new(),
            mac_address: String::new(),
            cloned_mac: String::new(),
            mac_randomization: MacRandomizationChoice::Default,
            mtu: String::new(),
            powersave: PowersaveChoice::Default,
            wake_on_wlan: String::new(),
        }
    }
}

/// Mobile broadband (GSM / CDMA) fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MobileForm {
    /// `gsm` or `cdma`.
    pub mobile_type: String,
    pub apn: String,
    pub number: String,
    pub username: String,
    pub password: String,
    pub password_hidden: bool,
}

impl Default for MobileForm {
    fn default() -> Self {
        Self {
            mobile_type: "gsm".into(),
            apn: String::new(),
            number: String::new(),
            username: String::new(),
            password: String::new(),
            password_hidden: true,
        }
    }
}

/// Wired / Ethernet hardware fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EthernetForm {
    pub mac_address: String,
    pub cloned_mac: String,
    pub mtu: String,
    pub auto_negotiate: bool,
    pub speed: String,
    pub duplex: DuplexChoice,
    /// `wake-on-lan` bitmask as text; empty leaves the NM default.
    pub wake_on_lan: String,
}

impl Default for EthernetForm {
    fn default() -> Self {
        Self {
            mac_address: String::new(),
            cloned_mac: String::new(),
            mtu: String::new(),
            auto_negotiate: true,
            speed: String::new(),
            duplex: DuplexChoice::Automatic,
            wake_on_lan: String::new(),
        }
    }
}

/// NM system proxy section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyForm {
    pub method: ProxyMethodChoice,
    pub browser_only: bool,
    pub pac_url: String,
    pub pac_script: String,
}

impl Default for ProxyForm {
    fn default() -> Self {
        Self {
            method: ProxyMethodChoice::None,
            browser_only: false,
            pac_url: String::new(),
            pac_script: String::new(),
        }
    }
}

/// Typed OpenVPN options pulled out of `vpn.data`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenVpnForm {
    pub connection_type: OvpnConnectionType,
    /// `proto-tcp=yes`.
    pub proto_tcp: bool,
    pub cipher: String,
    pub auth: String,
    pub tunnel_mtu: String,
    pub ca: String,
    pub cert: String,
    pub key: String,
    /// Private-key password (`cert-pass` secret).
    pub key_password: String,
    pub key_password_hidden: bool,
    /// TLS-auth / static key file (`ta`).
    pub tls_auth: String,
    /// Key direction (`ta-dir`): empty, `0` or `1`.
    pub ta_dir: String,
    pub tls_crypt: String,
    pub tls_crypt_v2: String,
    pub compress: String,
    pub proxy_type: OvpnProxyType,
    pub proxy_server: String,
    pub proxy_port: String,
    pub http_proxy_username: String,
}

impl Default for OpenVpnForm {
    fn default() -> Self {
        Self {
            connection_type: OvpnConnectionType::Password,
            proto_tcp: false,
            cipher: String::new(),
            auth: String::new(),
            tunnel_mtu: String::new(),
            ca: String::new(),
            cert: String::new(),
            key: String::new(),
            key_password: String::new(),
            key_password_hidden: true,
            tls_auth: String::new(),
            ta_dir: String::new(),
            tls_crypt: String::new(),
            tls_crypt_v2: String::new(),
            compress: String::new(),
            proxy_type: OvpnProxyType::None,
            proxy_server: String::new(),
            proxy_port: String::new(),
            http_proxy_username: String::new(),
        }
    }
}

/// One WireGuard peer row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WgPeerForm {
    pub public_key: String,
    pub endpoint: String,
    /// Comma-separated CIDR list.
    pub allowed_ips: String,
    pub preshared_key: String,
    pub keepalive: String,
}

impl WgPeerForm {
    pub fn is_blank(&self) -> bool {
        *self == Self::default()
    }
}

/// VPN / WireGuard editor fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VpnForm {
    pub service_type: String,
    pub user_name: String,
    pub password: String,
    pub password_hidden: bool,
    /// Gateway / remote host from plugin data.
    pub gateway: String,
    pub persistent: bool,
    /// Extra `vpn.data` entries as `key=value` lines.
    pub data_lines: String,
    /// WireGuard listen port.
    pub wg_listen_port: String,
    pub wg_mtu: String,
    pub wg_fwmark: String,
    pub private_key: String,
    pub private_key_hidden: bool,
    pub peer_routes: bool,
    pub peers: Vec<WgPeerForm>,
    /// OpenVPN options (only used when the service type contains `openvpn`).
    pub ovpn: OpenVpnForm,
}

impl Default for VpnForm {
    fn default() -> Self {
        Self {
            service_type: String::new(),
            user_name: String::new(),
            password: String::new(),
            password_hidden: true,
            gateway: String::new(),
            persistent: false,
            data_lines: String::new(),
            wg_listen_port: String::new(),
            wg_mtu: String::new(),
            wg_fwmark: String::new(),
            private_key: String::new(),
            private_key_hidden: true,
            peer_routes: true,
            peers: Vec::new(),
            ovpn: OpenVpnForm::default(),
        }
    }
}

/// Snapshot used to emit dirty-only patches on save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorBaseline {
    pub name: String,
    pub autoconnect: bool,
    pub autoconnect_priority: i32,
    pub interface_name: String,
    pub all_users: bool,
    pub metered: MeteredChoice,
    pub zone: String,
    pub secondaries: String,
    pub mdns: ResolveModeChoice,
    pub llmnr: ResolveModeChoice,
    pub dns_over_tls: DnsOverTlsChoice,
    pub lldp: LldpChoice,
    pub wifi: Option<WifiForm>,
    pub ethernet: Option<EthernetForm>,
    pub mobile: Option<MobileForm>,
    pub enterprise: Option<EnterpriseForm>,
    pub vpn: Option<VpnForm>,
    pub proxy: ProxyForm,
    pub ipv4: IpFamilyForm,
    pub ipv6: IpFamilyForm,
}

/// Full editor form state.
#[derive(Clone, Debug)]
pub struct EditorForm {
    pub mode: EditorMode,
    pub kind: ConnectionKind,
    pub panel: EditorPanel,
    /// Nested page title (owned so `Page::header` can borrow it).
    pub title: String,
    /// Parent page label for the back button.
    pub parent_title: String,
    pub name: String,
    pub autoconnect: bool,
    pub autoconnect_priority: i32,
    /// Empty means unbound / leave unset.
    pub interface_name: String,
    /// When true, `connection.permissions` is empty (system/all users).
    pub all_users: bool,
    pub metered: MeteredChoice,
    pub zone: String,
    /// Comma-separated secondary connection UUIDs.
    pub secondaries: String,
    pub mdns: ResolveModeChoice,
    pub llmnr: ResolveModeChoice,
    pub dns_over_tls: DnsOverTlsChoice,
    pub lldp: LldpChoice,
    pub wifi: Option<WifiForm>,
    pub ethernet: Option<EthernetForm>,
    pub mobile: Option<MobileForm>,
    pub enterprise: Option<EnterpriseForm>,
    pub vpn: Option<VpnForm>,
    pub proxy: ProxyForm,
    pub ipv4: IpFamilyForm,
    pub ipv6: IpFamilyForm,
    pub baseline: Option<EditorBaseline>,
    pub error: Option<String>,
    pub saving: bool,
}

impl EditorForm {
    pub fn create(kind: ConnectionKind) -> Self {
        let (title, parent_title) = match kind {
            ConnectionKind::Wifi => (fl!("connection-editor", "add-wifi"), fl!("wifi")),
            ConnectionKind::Wired => (fl!("connection-editor", "add-wired"), fl!("wired")),
            ConnectionKind::Vpn => (fl!("connection-editor", "edit-vpn"), fl!("vpn")),
            ConnectionKind::Mobile => (fl!("connection-editor", "edit-mobile"), fl!("mobile-broadband")),
        };
        Self {
            mode: EditorMode::Create,
            kind,
            panel: EditorPanel::Main,
            title,
            parent_title,
            name: String::new(),
            autoconnect: true,
            autoconnect_priority: 0,
            interface_name: String::new(),
            all_users: true,
            metered: MeteredChoice::Unknown,
            zone: String::new(),
            secondaries: String::new(),
            mdns: ResolveModeChoice::default(),
            llmnr: ResolveModeChoice::default(),
            dns_over_tls: DnsOverTlsChoice::default(),
            lldp: LldpChoice::default(),
            wifi: matches!(kind, ConnectionKind::Wifi).then(WifiForm::default),
            ethernet: matches!(kind, ConnectionKind::Wired).then(EthernetForm::default),
            mobile: matches!(kind, ConnectionKind::Mobile).then(MobileForm::default),
            enterprise: matches!(kind, ConnectionKind::Wifi | ConnectionKind::Wired)
                .then(EnterpriseForm::default),
            vpn: matches!(kind, ConnectionKind::Vpn).then(VpnForm::default),
            proxy: ProxyForm::default(),
            ipv4: IpFamilyForm::auto(),
            ipv6: IpFamilyForm::ipv6_default(),
            baseline: None,
            error: None,
            saving: false,
        }
    }

    pub fn baseline_from_self(&self) -> EditorBaseline {
        EditorBaseline {
            name: self.name.clone(),
            autoconnect: self.autoconnect,
            autoconnect_priority: self.autoconnect_priority,
            interface_name: self.interface_name.clone(),
            all_users: self.all_users,
            metered: self.metered,
            zone: self.zone.clone(),
            secondaries: self.secondaries.clone(),
            mdns: self.mdns,
            llmnr: self.llmnr,
            dns_over_tls: self.dns_over_tls,
            lldp: self.lldp,
            wifi: self.wifi.clone(),
            ethernet: self.ethernet.clone(),
            mobile: self.mobile.clone(),
            enterprise: self.enterprise.clone(),
            vpn: self.vpn.clone(),
            proxy: self.proxy.clone(),
            ipv4: self.ipv4.clone(),
            ipv6: self.ipv6.clone(),
        }
    }

    /// Title shown in the nested header for the current panel.
    pub fn header_title(&self) -> String {
        match self.panel {
            EditorPanel::Main => self.title.clone(),
            other => other.title(),
        }
    }

    /// Parent label for the nested header back button.
    pub fn header_parent(&self) -> String {
        match self.panel {
            EditorPanel::Main => self.parent_title.clone(),
            _ => self.title.clone(),
        }
    }

    pub fn open_panel(&mut self, panel: EditorPanel) {
        self.panel = panel;
    }

    pub fn close_panel(&mut self) {
        self.panel = EditorPanel::Main;
    }

    pub fn uuid(&self) -> Option<&str> {
        match &self.mode {
            EditorMode::Edit { uuid } => Some(uuid.as_str()),
            EditorMode::Create => None,
        }
    }

    /// Sets the Wi-Fi PSK/WEP key and refreshes the baseline.
    pub fn set_wifi_password(&mut self, password: String) {
        if let Some(wifi) = self.wifi.as_mut() {
            wifi.password = password;
        }
        self.baseline = Some(self.baseline_from_self());
    }

    /// Sets the 802.1X password and refreshes the baseline.
    pub fn set_enterprise_password(&mut self, password: String) {
        if let Some(enterprise) = self.enterprise.as_mut() {
            enterprise.password = password;
        }
        self.baseline = Some(self.baseline_from_self());
    }

    /// Sets the VPN password and refreshes the baseline.
    pub fn set_vpn_password(&mut self, password: String) {
        if let Some(vpn) = self.vpn.as_mut() {
            vpn.password = password;
        }
        self.baseline = Some(self.baseline_from_self());
    }
}
