# Known limits

What the app can't do, or does differently on some systems. The app uses the web
view of the system, and most limits come from there.

## Every system

- **Proxies**: The app can't log in to a proxy. It uses new proxy settings after a
  restart. Only Windows has PAC scripts for the app alone, and users can't add
  organizations with one. On macOS, the app can't go around the proxy of the
  system, and its own proxy is for all addresses. Every page there goes through a
  tunnel (`CONNECT`) of the proxy. If the proxy allows tunnels only to port 443,
  servers without `https` don't open.
- **Certificates of users**: Servers that ask the user for a certificate don't
  work.
- **Logging in through another site**: On the page of that site, F5, Alt and the
  zoom keys of the number pad do nothing. The menu works.

## macOS and Windows

- **A page that doesn't respond**: The app doesn't notice it. Try **Reload** in the
  menu. If that doesn't help, quit the app and start it again.
- **Spelling**: The languages are in the settings of the system.

## macOS

- **Logging in through another site**: If that site doesn't load, the login page
  stays, without a message.

## Windows

- **Minimized window**: When it comes back, it doesn't have the keyboard until the
  user clicks into the page.
- **Shortcuts**: Most shortcuts of the menu, such as `Ctrl+1`, do nothing, because
  the web view keeps the keys. Use the menu.
- **Logging in through another site**: If that site has a bad certificate, the app
  says that it doesn't answer.
- **Downloads**: A program, such as an .exe or .msi file, may never finish
  downloading on the first day with an organization. The app doesn't say so. Open
  the organization in a browser to download it.

## Linux

- **Tray icon**: It needs a desktop that supports `StatusNotifierItem`. Some
  simple trays don't.
- **Wayland**: **Zulip** in the menu of the tray icon and a second start show a
  hidden window. They can't bring a window to the front that others cover.
- **Memory**: With many organizations that load again often, the app can need more
  memory over days, because WebKitGTK keeps some of old pages. A restart frees it.
- **Uploads**: If the app can't read a file, the upload never ends. Cancel it.
- **Videos**: MP4 needs a plugin for GStreamer. The packages recommend it, so it
  is only missing if somebody left it out.
- **Shortcuts**: If the only keyboard layout has no Latin letters, shortcuts with
  letters don't work. Add a Latin layout to the system.
- **Fonts**: A font that is a link to another folder in the home folder is
  [missing](architecture.md#isolation-of-pages-on-linux).
- **Screen readers**: Before ATK 2.46, such as on Ubuntu 22.04, they don't hear
  the app's messages.
