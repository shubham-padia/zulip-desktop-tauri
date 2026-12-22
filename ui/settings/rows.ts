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
    rows: Row[];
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
    }: {
        label: string;
        hint?: string;
    },
): Row {
    const id = `setting-${name}`;
    const is_locked = locked.includes(name);
    const description = [hint === undefined ? "" : `${id}-hint`, is_locked ? `${id}-lock` : ""]
        .join(" ")
        .trim();

    return {
        label,
        search_text: hint ?? "",
        content: html`<div class="setting is-check ${is_locked ? "is-off" : ""}">
            <label class="checkbox"
                ><input
                    type="checkbox"
                    id=${id}
                    .checked=${live(settings[name])}
                    ?disabled=${is_locked}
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
                        hint === undefined ? nothing : html`<small id="${id}-hint">${hint}</small>`
                    }</span
                ></label
            >${is_locked ? locked_line(`${id}-lock`) : nothing}
        </div>`,
    };
}
