import {type TemplateResult, html, nothing} from "lit-html";
import {live} from "lit-html/directives/live.js";

import type {EffectiveSettings} from "../../generated/EffectiveSettings.ts";
import type {SpellingLanguages} from "../../generated/SpellingLanguages.ts";
import type {Theme} from "../../generated/Theme.ts";
import * as actions from "../actions.ts";
import * as commands from "../commands.ts";
import {$t, get_language_display_name} from "../i18n.ts";
import {get_platform} from "../platform.ts";

import {Answer} from "./answer.ts";
import {type SettingsIconName, render_settings_icon} from "./icons.ts";
import * as setting_rows from "./setting_rows.ts";
import type {Row, Section} from "./setting_rows.ts";
import {settings_state} from "./settings_state.ts";

// Each language needs memory for its dictionary.
const MAX_SPELLING_LANGUAGES = 3;

const languages = new Answer(async () => commands.list_languages());

const spelling_languages = new Answer(async () => commands.list_spelling_languages());

export function build_general_section(settings: EffectiveSettings): Section {
    const is_macos = get_platform() === "macos";
    return {
        section_id: "general",
        name: $t({defaultMessage: "General"}),
        icon_name: "settings",
        groups: [
            {
                title: $t({defaultMessage: "Appearance"}),
                rows: [build_language_row(settings), build_theme_row(settings)],
            },
            {
                title: $t({defaultMessage: "Startup"}),
                rows: [
                    setting_rows.build_checkbox_row(settings, "start_at_login", {
                        label: $t({defaultMessage: "Start Zulip when you log in to your computer"}),
                    }),
                    setting_rows.build_checkbox_row(settings, "start_minimized", {
                        label: $t({defaultMessage: "Start with the window hidden"}),
                    }),
                ],
            },
            {
                title: $t({defaultMessage: "Window"}),
                rows: [
                    setting_rows.build_checkbox_row(settings, "show_sidebar", {
                        label: $t({defaultMessage: "Show the organization list"}),
                    }),
                    setting_rows.build_checkbox_row(settings, "show_tray_icon", {
                        label: is_macos
                            ? $t({defaultMessage: "Show Zulip in the menu bar"})
                            : $t({defaultMessage: "Show Zulip in the system tray"}),
                    }),
                    ...(is_macos
                        ? []
                        : [
                              setting_rows.build_checkbox_row(settings, "hide_menu_bar", {
                                  label: $t({
                                      defaultMessage: "Hide the menu bar until you press Alt",
                                  }),
                              }),
                          ]),
                    setting_rows.build_checkbox_row(settings, "quit_on_close", {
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
            {title: $t({defaultMessage: "Spelling"}), rows: build_spelling_rows(settings)},
        ],
    };
}

function build_language_row({settings, locked}: EffectiveSettings): Row {
    const id = "setting-language";
    const is_locked = locked.includes("language");
    // An administrator or an older version can have set another language.
    const locales = new Set(languages.get(""));
    if (settings.language !== null) {
        locales.add(settings.language);
    }
    return setting_rows.build_setting_row({
        id,
        label: $t({defaultMessage: "Language"}),
        is_locked,
        is_field: true,
        control: setting_rows.render_picker({
            id,
            options: [
                {value: "", name: $t({defaultMessage: "System default"})},
                ...get_language_options([...locales]),
            ],
            value: settings.language ?? "",
            is_disabled: is_locked,
            described_by: setting_rows.get_description_ids(id, {is_locked}),
            on_choose(locale) {
                actions.change_setting("language", locale === "" ? null : locale);
            },
        }),
    });
}

function get_language_options(locales: string[]): {value: string; name: string}[] {
    const options = locales.map((locale) => ({
        value: locale,
        name: get_language_display_name(locale),
    }));
    // eslint-disable-next-line unicorn/no-array-sort -- Old web views don't have toSorted.
    return options.sort((a, b) => a.name.localeCompare(b.name));
}

function build_theme_row({settings, locked}: EffectiveSettings): Row {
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
                    actions.change_setting("theme", theme);
                }}
            /><span>${render_settings_icon(icon_name)}${name}</span></label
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
            ${is_locked ? setting_rows.render_locked_line("setting-theme-lock") : nothing}
        </div>`,
    };
}

function build_spelling_rows(settings: EffectiveSettings): Row[] {
    const checkbox = setting_rows.build_checkbox_row(settings, "check_spelling", {
        label: $t({defaultMessage: "Check spelling while you type"}),
        ...(get_platform() === "macos" && {
            hint: $t({defaultMessage: "Uses the languages chosen in System Settings."}),
        }),
        ...(get_platform() === "windows" && {
            hint: $t({defaultMessage: "Uses the languages chosen in Windows Settings."}),
        }),
    });
    const languages = spelling_languages.get(String(settings_state.visit));
    return languages === undefined || languages.available.length === 0
        ? [checkbox]
        : [checkbox, build_spelling_languages_row(settings, languages)];
}

function build_spelling_languages_row(
    {settings, locked}: EffectiveSettings,
    {available, default: default_languages}: SpellingLanguages,
): Row {
    const id = "setting-spelling_languages";
    const hint = $t({defaultMessage: "Up to three."});
    const is_locked = locked.includes("spelling_languages");
    const is_off = is_locked || !settings.check_spelling;
    const chosen = settings.spelling_languages ?? default_languages;
    const is_full = chosen.length >= MAX_SPELLING_LANGUAGES;

    const chips = chosen.map((locale) => {
        const name = get_language_display_name(locale);
        return html`<span class="chip"
            >${name}<button
                type="button"
                aria-label=${$t({defaultMessage: "Remove {name}"}, {name})}
                ?disabled=${is_off}
                @click=${() => {
                    actions.change_setting(
                        "spelling_languages",
                        chosen.filter((other) => other !== locale),
                    );
                    // This button is gone now.
                    document.querySelector<HTMLElement>(`#${id}`)?.focus();
                }}
            >
                ${render_settings_icon("x")}
            </button></span
        >`;
    });
    const menu = setting_rows.render_picker({
        id,
        options: [
            {value: "", name: $t({defaultMessage: "Add a language"})},
            ...get_language_options(available.filter((locale) => !chosen.includes(locale))),
        ],
        value: "",
        is_short: true,
        is_disabled: is_off,
        described_by: setting_rows.get_description_ids(id, {hint, is_locked}),
        on_choose(locale) {
            actions.change_setting("spelling_languages", [...chosen, locale]);
            // The menu is gone after the last one.
            [...document.querySelectorAll<HTMLElement>(`#${id}, .chip button`)].at(-1)?.focus();
        },
    });
    return setting_rows.build_setting_row({
        id,
        label: $t({defaultMessage: "Spelling languages"}),
        hint,
        is_field: !is_full,
        is_locked,
        is_off,
        control: html`${chips}${is_full ? nothing : menu}`,
    });
}
