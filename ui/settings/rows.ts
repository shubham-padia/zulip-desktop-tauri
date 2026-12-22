// The parts that the sections of the settings consist of.

import {type TemplateResult, html} from "lit-html";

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

export function locked_line(id: string): TemplateResult {
    return html`<p class="lock" id=${id}>
        ${settings_icon("lock")}${$t({defaultMessage: "Set by your administrator"})}
    </p>`;
}
