// The settings of the app.

import {type TemplateResult, html} from "lit-html";
import {ifDefined} from "lit-html/directives/if-defined.js";
import {keyed} from "lit-html/directives/keyed.js";

import type {Snapshot} from "../../generated/Snapshot.ts";
import {run} from "../actions.ts";
import * as commands from "../commands.ts";
import {$t} from "../i18n.ts";
import {redraw} from "../redraw.ts";

import {general_section} from "./general.ts";
import {settings_icon} from "./icons.ts";
import {organizations_section} from "./organizations.ts";
import type {Group, Section} from "./rows.ts";
import {settings_state, show_section} from "./state.ts";

function all_sections(snapshot: Snapshot): Section[] {
    return [general_section(snapshot.settings), organizations_section(snapshot)];
}

export function settings_page(snapshot: Snapshot): TemplateResult {
    const sections = all_sections(snapshot);
    const current = sections.find(({section_id}) => section_id === settings_state.section_id)!;
    return html`<div class="settings">
        ${navigation(sections, current)}
        <header>
            <h2>${current.name}</h2>
        </header>
        ${keyed(
            // A new element starts at the top.
            current.section_id,
            html`<main tabindex="-1">${section_content(current)}</main>`,
        )}
    </div>`;
}

export function close_settings(): void {
    run(commands.show_view("organization"));
}

export function handle_escape(): void {
    close_settings();
}

function navigation(sections: Section[], current: Section): TemplateResult {
    return html`<nav aria-label=${$t({defaultMessage: "App settings"})}>
        <h1>
            <button
                type="button"
                class="header-back"
                aria-label=${$t({defaultMessage: "Close settings"})}
                title=${$t({defaultMessage: "Close settings (Esc)"})}
                @click=${close_settings}
            >
                ${settings_icon("arrow-left")}</button
            ><span>${$t({defaultMessage: "App settings"})}</span>
        </h1>
        <ul @keydown=${move_between_sections}>
            ${sections.map(
                ({section_id, name, icon_name}) =>
                    html`<li>
                        <button
                            type="button"
                            title=${name}
                            aria-current=${ifDefined(
                                section_id === current.section_id ? "page" : undefined,
                            )}
                            @click=${() => {
                                show_section(section_id);
                                redraw();
                            }}
                        >
                            ${settings_icon(icon_name)}<span>${name}</span>
                        </button>
                    </li>`,
            )}
        </ul>
    </nav>`;
}

function move_between_sections(event: KeyboardEvent): void {
    const {key, target} = event;
    if ((key !== "ArrowUp" && key !== "ArrowDown") || !(target instanceof Element)) {
        return;
    }
    event.preventDefault();
    const item = target.closest("li");
    const next = key === "ArrowUp" ? item?.previousElementSibling : item?.nextElementSibling;
    next?.querySelector("button")?.focus();
}

function section_content({groups}: Section): TemplateResult {
    return html`<section>${groups.map((group) => group_content(group))}</section>`;
}

function group_content({title, rows}: Group): TemplateResult {
    return html`<div class="settings-group" role="group" aria-label=${title}>
        <h3>${title}</h3>
        ${rows.map(({content}) => content)}
    </div>`;
}
