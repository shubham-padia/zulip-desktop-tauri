// The parts that the sections of the settings consist of.

import {type TemplateResult, html, nothing} from "lit-html";
import {ifDefined} from "lit-html/directives/if-defined.js";
import {live} from "lit-html/directives/live.js";

import type {EffectiveSettings} from "../../generated/EffectiveSettings.ts";
import type {Settings} from "../../generated/Settings.ts";
import {change_setting} from "../actions.ts";
import {$t} from "../i18n.ts";

import {type SettingsIconName, settings_icon} from "./icons.ts";
import type {SectionId} from "./state.ts";

export type Row = {
    label: string;
    // What the search finds, besides the label.
    search_text?: string;
    content: TemplateResult;
};

export type Group = {
    title: string;
    // A title that only repeats another one is for screen readers.
    is_title_hidden?: boolean;
    rows: Row[];
    note?: string;
};

export type Section = {
    section_id: SectionId;
    name: string;
    icon_name: SettingsIconName;
    groups: Group[];
};

type BooleanSetting = {
    [Name in keyof Settings]: Settings[Name] extends boolean ? Name : never;
}[keyof Settings];

export function locked_line(id: string): TemplateResult {
    return html`<p class="lock" id=${id}>
        ${settings_icon("lock")}${$t({defaultMessage: "Set by your administrator"})}
    </p>`;
}

export function checkbox_row(
    {settings, locked}: EffectiveSettings,
    name: BooleanSetting,
    {
        label,
        hint,
        value_while_do_not_disturb,
    }: {
        label: string;
        hint?: string;
        // Do not disturb decides about some settings while it is on.
        value_while_do_not_disturb?: boolean;
    },
): Row {
    const id = `setting-${name}`;
    const is_locked = locked.includes(name);
    const is_quiet = settings.do_not_disturb && value_while_do_not_disturb !== undefined;
    const is_disabled = is_locked || is_quiet;
    const shown_hint =
        is_quiet && !is_locked ? $t({defaultMessage: "Set by Do not disturb."}) : hint;
    const is_checked = is_quiet ? value_while_do_not_disturb : settings[name];
    const description = [
        shown_hint === undefined ? "" : `${id}-hint`,
        is_locked ? `${id}-lock` : "",
    ]
        .join(" ")
        .trim();

    return {
        label,
        search_text: hint ?? "",
        content: html`<div class="setting is-check ${is_disabled ? "is-off" : ""}">
            <label class="checkbox"
                ><input
                    type="checkbox"
                    id=${id}
                    .checked=${live(is_checked)}
                    ?disabled=${is_disabled}
                    aria-labelledby="${id}-label"
                    aria-describedby=${ifDefined(description === "" ? undefined : description)}
                    @change=${({currentTarget: input}: Event) => {
                        if (input instanceof HTMLInputElement) {
                            change_setting(name, input.checked);
                        }
                    }}
                /><i>${settings_icon("check")}</i
                ><span
                    ><span id="${id}-label">${label}</span>${
                        shown_hint === undefined
                            ? nothing
                            : html`<small id="${id}-hint">${shown_hint}</small>`
                    }</span
                ></label
            >${is_locked ? locked_line(`${id}-lock`) : nothing}
        </div>`,
    };
}
