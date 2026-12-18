# Testing

This document provides a regression testing checklist for COSMIC Settings and the COSMIC Settings Daemon. The checklist provides a starting point for Quality Assurance reviews.

## Checklist

### Network & Wireless

#### Hub presence

- [ ] Wi-Fi / Wired rows appear only when matching NM devices exist.
- [ ] Mobile Broadband appears when a modem is present or a gsm/cdma profile exists; hidden otherwise.
- [ ] Bluetooth Network appears only with an NM Bluetooth device or saved `bluetooth` profile.
- [ ] Virtual Networks appears only with VLAN/bond/bridge/team devices or matching saved profiles.
- [ ] VPN is always listed.

#### Connection editor (Advanced)

- [ ] Main editor shows essentials (name, autoconnect, type fields, IP method) plus Advanced rows.
- [ ] Advanced → Hardware / IP & routes / Security / Proxy open nested panels; back returns to Main.
- [ ] Save/Cancel remain on Main; Advanced edits apply to the same form.

#### Wi-Fi

- [ ] Able to disconnect from and connect to a network.
- [ ] Add network appears as a list row (like Network & wireless items), not a plain button.
- [ ] Add network opens the native connection editor (not nm-connection-editor).
- [ ] Create a Wi-Fi profile, save it, reopen Settings, and confirm fields persist.
- [ ] Editing a known network shows the saved Wi-Fi password (reveal with the eye icon).
- [ ] Edit advanced Wi-Fi fields via Advanced → Hardware: mode, band/channel, BSSID, cloned MAC, MAC randomization, MTU, powersave, wake-on-WLAN.
- [ ] Configure WPA Enterprise (802.1X) under Advanced → Security with identity/password and Browse for CA/user cert/key.
- [ ] Configure multiple IPv4/IPv6 addresses and static routes under Advanced → IP; DHCP hostname; IPv6 privacy/addr-gen-mode.
- [ ] Configure general extras under Advanced (metered, zone, all-users, mDNS, LLMNR, DNS-over-TLS, LLDP).
- [ ] Configure proxy under Advanced → Proxy and confirm it persists.
- [ ] Editing one field leaves unrelated NM keys intact (`nmcli connection show <uuid>`).

#### Wired

- [ ] Add profile appears as a list row and opens the native connection editor.
- [ ] Edit Ethernet fields under Advanced → Hardware: cloned MAC, MTU, auto-negotiate, speed, duplex, wake-on-LAN.
- [ ] Enable 802.1X on a wired profile (including Browse for certs) under Advanced → Security and save/reopen.
- [ ] Edit IP extras under Advanced → IP (routes, never-default, ignore-auto-DNS/routes, DHCP options) and confirm settings.

#### Mobile Broadband

- [ ] Page opens from the hub when a modem or gsm/cdma profile is present.
- [ ] Add/edit a gsm profile (APN, username/password) in the native editor and confirm it persists.
- [ ] Edit IP / proxy via Advanced panels.

#### VPN

- [ ] Add VPN appears as a list row.
- [ ] Import a VPN config still works.
- [ ] Edit OpenVPN fields (auth type, cipher, TLS keys via Browse, proxy) in the native editor.
- [ ] Edit WireGuard private key, peers (endpoint/allowed IPs/PSK/keepalive), listen port/MTU/fwmark.
- [ ] Edit generic VPN gateway/username/password/persistent/extra data.

#### Bluetooth

- [ ] Bluetooth device connects.
- [ ] Paired device can be disconnected & reconnected.
- [ ] Paired device can be forgotten & connecting again works.
- [ ] Network & Wireless → Bluetooth Network lists NM Bluetooth devices / `bluetooth` profiles when present.

### Desktop

#### Wallpaper

- [ ] Clicking a different wallpaper switches to it immediately
- [ ] Leaving the page and coming back does not change the wallpaper

#### Appearance

- [ ] Open a COSMIC app and a GNOME app. When switching between Dark and Light mode, the COSMIC app switches immediately, and the GNOME app switches after restarting.
- [ ] Changing the accent color works.
- [ ] Changing the roundness style works and does not affect other aspects of the theme (e.g. color mode).
- [ ] Changing the interface density works.

#### Panel

- [ ] Enable tiling. "Automatically hide panel" takes effect immediately.
- [ ] Disable tiling; maximize a window. "Automatically hide panel" takes effect immediately.

#### Dock

- [ ] Enable tiling. "Automatically hide dock" takes effect immediately.
- [ ] Disable tiling; maximize a window. "Automatically hide dock" takes effect immediately.
- [ ] Changing position on screen works.
- [ ] All Style settings take effect as expected.

### Displays

- [ ] Plug in a second display. Displays can be rearranged via dragging.
- [ ] Display mirroring works.

### Sound

- [ ] Output & Input volume sliders work independently
- [ ] Output balance slider works & doesn't get reset by volume slider
- [ ] Amplification toggles work as expected
- [ ] Device profiles can be changed & reflect as expected on the main Sound page
- [ ] Applications using sound appear on the Applications sub-page
- [ ] Application volume and mute controls only affect the selected playback stream
- [ ] Closing an playback stream removes it from the Applications sub-page

### Power & Battery

- [ ] Changing power mode takes effect and is reflected by top panel applet.

### Input Devices

#### Touchpad

- [ ] All click behavior settings work as expected.
- [ ] All scrolling settings work as expected.

### Applications

#### Default Applications

- [ ] Changing the default terminal affects Super-T shortcut.

#### X11 Applications Compatibility

- [ ] Global Shortcuts in X11 Applications work (in e.g. Discord).

### Time & Language

#### Date & Time

- [ ] Changing time zone works.
- [ ] Toggling 24-hour time takes effect in Settings preview, on top panel, and on the lock screen.
- [ ] Toggling seconds takes effect in Settings preview and on top panel.
- [ ] Changing first day of week takes effect in Calendar applet.
- [ ] Turning date on/off for applet works.

### System & Accounts

#### About

- [ ] Changing hostname works (check terminal prompt).
