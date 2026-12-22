# Managed installations

An administrator can choose organizations and settings for everybody who
uses a computer. Put them in a file named `global_config.json`, which only
administrators can change:

| System       | Folder                                  |
| ------------ | --------------------------------------- |
| macOS, Linux | `/etc/zulip-desktop-config`             |
| Windows      | `C:\Program Files\Zulip-Desktop-Config` |

For example:

```json
{
  "presetOrganizations": ["https://chat.zulip.org"],
  "autoUpdate": false
}
```

The app reads the file when it starts.

- **`presetOrganizations`**: The app adds these organizations for each user.
  Users can add others, but can't remove these. If a user has several accounts
  on one of these servers, the last one has to stay. An organization that you take
  out of the file stays in the app until the user removes it. If a server moves,
  the app follows it to the new address, and still knows it by the one in the
  file. For an address without `https`, anybody in the same network can claim
  that the server has moved.
- Any other name chooses a setting, which users then can't change:

| Name                    | With `true`, the app                                                           | Default |
| ----------------------- | ------------------------------------------------------------------------------ | ------- |
| `autoHideMenubar`       | hides the menu bar until the user presses Alt (Windows and Linux)              | `false` |
| `autoUpdate`            | looks for updates, and installs them when it quits                             | `true`  |
| `badgeOption`           | shows the number of unread messages on its icon (on Linux, only some desktops) | `true`  |
| `betaUpdate`            | also installs beta versions, if `autoUpdate` is on                             | `false` |
| `dnd`                   | shows no notifications and plays no sounds                                     | `false` |
| `enableSpellchecker`    | checks spelling                                                                | `true`  |
| `flashTaskbarOnMessage` | flashes its taskbar button for new messages (Windows)                          | `true`  |
| `promptDownload`        | asks where to save each download                                               | `false` |
| `quitOnClose`           | quits when the user closes the window                                          | `false` |
| `showNotification`      | shows notifications                                                            | `true`  |
| `showSidebar`           | shows the organizations at the side of the window                              | `true`  |
| `silent`                | plays no notification sounds                                                   | `false` |
| `startAtLogin`          | starts when the user logs in to the computer                                   | `false` |
| `startMinimized`        | starts without showing its window                                              | `false` |
| `trayIcon`              | shows an icon in the system tray                                               | `true`  |

Some settings have other values:

| Name                    | Value                                          | Example            |
| ----------------------- | ---------------------------------------------- | ------------------ |
| `appLanguage`           | The language of the app                        | `"de"`             |
| `customCSS`             | A CSS file that changes how organizations look | `"/etc/zulip.css"` |
| `downloadsPath`         | The folder for downloads                       | `"/srv/downloads"` |
| `spellcheckerLanguages` | The languages for checking spelling (Linux)    | `["de", "en-US"]`  |

To choose how the app connects to the internet, set `useSystemProxy` to `true`
for the proxy of the computer, or `useManualProxy` to `true` for the proxy in
these settings:

| Name          | Value                                            | Example                      |
| ------------- | ------------------------------------------------ | ---------------------------- |
| `proxyPAC`    | The address of a PAC script (Windows)            | `"http://example.com/p.pac"` |
| `proxyRules`  | The proxy servers, if there is no PAC script     | `"http://example.com:3128"`  |
| `proxyBypass` | The addresses to reach without it (not on macOS) | `"*.example.com"`            |

If you choose `useManualProxy` without an address, users can enter one in the
settings. Until then, the app uses no proxy, except on macOS, where it uses the
one of the computer. If it can't use the proxy that you chose, it doesn't
connect, so that nothing goes around it.

The names are those of zulip-desktop, so the same file works for both apps. The
app ignores a name that it doesn't know, and writes a warning to its log.

If the app can't read the file, it shows an error when it starts, and its log
says why. This happens, for example, if a comma is missing, or if a value is
`"true"` instead of `true`. The app doesn't connect or update itself until you
repair the file and start the app again, because it can't know whether you
chose a proxy or turned updates off.

With `autoUpdate` set to `false`, users can still look for an update themselves
and install it.
