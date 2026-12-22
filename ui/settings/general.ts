import {type TemplateResult, html, nothing} from "lit-html";
import {live} from "lit-html/directives/live.js";

import type {EffectiveSettings} from "../../generated/EffectiveSettings.ts";
import type {Theme} from "../../generated/Theme.ts";
import {change_setting} from "../actions.ts";
import {$t} from "../i18n.ts";
import {platform} from "../platform.ts";

import {type SettingsIconName, settings_icon} from "./icons.ts";
import {type Row, type Section, checkbox_row, locked_line} from "./rows.ts";

export function general_section(settings: EffectiveSettings): Section {
    const is_macos = platform() === "macos";
    return {
        section_id: "general",
        name: $t({defaultMessage: "General"}),
        icon_name: "settings",
        groups: [
            {title: $t({defaultMessage: "Appearance"}), rows: [theme_row(settings)]},
            {
                title: $t({defaultMessage: "Startup"}),
                rows: [
                    checkbox_row(settings, "start_at_login", {
                        label: $t({defaultMessage: "Start Zulip when you log in to your computer"}),
                    }),
                    checkbox_row(settings, "start_minimized", {
                        label: $t({defaultMessage: "Start with the window hidden"}),
                    }),
                ],
            },
            {
                title: $t({defaultMessage: "Window"}),
                rows: [
                    checkbox_row(settings, "show_sidebar", {
                        label: $t({defaultMessage: "Show the organization list"}),
                    }),
                    checkbox_row(settings, "show_tray_icon", {
                        label: is_macos
                            ? $t({defaultMessage: "Show Zulip in the menu bar"})
                            : $t({defaultMessage: "Show Zulip in the system tray"}),
                    }),
                    ...(is_macos
                        ? []
                        : [
                              checkbox_row(settings, "hide_menu_bar", {
                                  label: $t({
                                      defaultMessage: "Hide the menu bar until you press Alt",
                                  }),
                              }),
                          ]),
                    checkbox_row(settings, "quit_on_close", {
                        label: $t({defaultMessage: "Quit when you close the window"}),
                        ...(settings.settings.quit_on_close && {
                            hint: $t({
                                defaultMessage:
                                    "You won't get notifications while Zulip is closed.",
                            }),
                        }),
                    }),
                ],
            },
            {
                title: $t({defaultMessage: "Spelling"}),
                rows: [
                    checkbox_row(settings, "check_spelling", {
                        label: $t({defaultMessage: "Check spelling while you type"}),
                        ...(is_macos && {
                            hint: $t({
                                defaultMessage: "Uses the languages chosen in System Settings.",
                            }),
                        }),
                    }),
                ],
            },
        ],
    };
}

function theme_row({settings, locked}: EffectiveSettings): Row {
    const label = $t({defaultMessage: "Theme"});
    const hint = $t({
        defaultMessage: "For the app's own screens. Each organization has its own theme setting.",
    });
    const is_locked = locked.includes("theme");
    const theme_option = (
        theme: Theme,
        name: string,
        icon_name: SettingsIconName,
    ): TemplateResult =>
        html`<label
            ><input
                type="radio"
                name="theme"
                .checked=${live(settings.theme === theme)}
                ?disabled=${is_locked}
                @change=${() => {
                    change_setting("theme", theme);
                }}
            /><span>${settings_icon(icon_name)}${name}</span></label
        >`;
    return {
        label,
        search_text: hint,
        content: html`<div class="setting ${is_locked ? "is-off" : ""}">
            <div class="label" id="setting-theme">${label}</div>
            <small id="setting-theme-hint">${hint}</small>
            <div class="control">
                <div
                    class="segments"
                    role="radiogroup"
                    aria-labelledby="setting-theme"
                    aria-describedby="setting-theme-hint${is_locked ? " setting-theme-lock" : ""}"
                >
                    ${theme_option(
                        "automatic",
                        $t({defaultMessage: "Automatic"}),
                        "monitor",
                    )}${theme_option("light", $t({defaultMessage: "Light"}), "sun")}${theme_option(
                        "dark",
                        $t({defaultMessage: "Dark"}),
                        "moon",
                    )}
                </div>
            </div>
            ${is_locked ? locked_line("setting-theme-lock") : nothing}
        </div>`,
    };
}
