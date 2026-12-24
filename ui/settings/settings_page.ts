// The settings of the app.

import {type TemplateResult, html, nothing} from "lit-html";
import {ifDefined} from "lit-html/directives/if-defined.js";
import {keyed} from "lit-html/directives/keyed.js";
import {live} from "lit-html/directives/live.js";
import assert from "minimalistic-assert";

import type {OrganizationSnapshot} from "../../generated/OrganizationSnapshot.ts";
import type {Snapshot} from "../../generated/Snapshot.ts";
import * as actions from "../actions.ts";
import * as commands from "../commands.ts";
import {$t} from "../i18n.ts";
import * as organization_ui from "../organization_ui.ts";
import {redraw} from "../redraw.ts";

import {build_advanced_section} from "./advanced.ts";
import {build_files_section} from "./files.ts";
import {build_general_section} from "./general.ts";
import {render_settings_icon} from "./icons.ts";
import {build_network_section} from "./network.ts";
import {build_notifications_section} from "./notifications.ts";
import {build_organizations_section} from "./organizations.ts";
import type {Group, Section} from "./setting_rows.ts";
import {settings_state, show_section} from "./settings_state.ts";
import {build_shortcuts_section} from "./shortcuts.ts";
import {build_updates_section} from "./updates.ts";

function get_all_sections(snapshot: Snapshot): Section[] {
    const {settings} = snapshot;
    return [
        build_general_section(settings),
        build_notifications_section(settings),
        build_organizations_section(snapshot),
        build_files_section(settings),
        build_network_section(snapshot),
        build_shortcuts_section(),
        build_updates_section(snapshot),
        build_advanced_section(settings),
    ];
}

export function render_settings_page(snapshot: Snapshot): TemplateResult {
    const sections = get_all_sections(snapshot);
    const query = settings_state.query.trim();
    const current = sections.find(({section_id}) => section_id === settings_state.section_id);
    assert(current !== undefined);
    const is_searching = query !== "";
    // The list of shortcuts has nothing that takes the focus, so the keyboard
    // could not scroll it.
    const has_tab_stop = is_searching || current.section_id === "shortcuts";
    return html`<div class="settings">
        ${render_navigation(sections, is_searching ? undefined : current, organization_ui.get_active_organization(snapshot))}
        <header>
            <h2 id="settings-heading">
                ${is_searching ? $t({defaultMessage: "Search results"}) : current.name}
            </h2>
        </header>
        ${keyed(
            // A new element starts at the top.
            is_searching ? "search" : current.section_id,
            html`<main tabindex=${has_tab_stop ? "0" : "-1"} aria-labelledby="settings-heading">
                ${is_searching ? render_search_results(sections, query) : render_section_content(current)}
            </main>`,
        )}
    </div>`;
}

// How many settings a search has found, for screen readers.
export function get_search_announcement(snapshot: Snapshot): string {
    const query = settings_state.query.trim();
    if (query === "") {
        return "";
    }
    const count = get_matching_sections(get_all_sections(snapshot), query)
        .flatMap(({groups}) => groups)
        .flatMap(({rows}) => rows).length;
    return count === 0
        ? get_no_results_text(query)
        : $t(
              {defaultMessage: "{count, plural, one {# setting found} other {# settings found}}"},
              {count},
          );
}

function get_no_results_text(query: string): string {
    return $t({defaultMessage: "No settings match “{query}”."}, {query});
}

export function close_settings(): void {
    settings_state.query = "";
    actions.run_in_background(commands.show_view(settings_state.view_before));
}

// The first Escape ends a search.
export function handle_escape(): void {
    if (settings_state.query === "") {
        close_settings();
    } else {
        settings_state.query = "";
        redraw();
    }
}

function render_navigation(
    sections: Section[],
    current: Section | undefined,
    active: OrganizationSnapshot | undefined,
): TemplateResult {
    return html`<nav aria-label=${$t({defaultMessage: "App settings"})}>
        <header>
            <button
                type="button"
                class="header-back"
                aria-label=${$t({defaultMessage: "Close settings"})}
                title=${$t({defaultMessage: "Close settings (Esc)"})}
                @click=${close_settings}
            >
                ${render_settings_icon("arrow-left")}
            </button>
            <h1>${$t({defaultMessage: "App settings"})}</h1>
        </header>
        <label class="settings-search"
            >${render_settings_icon("search")}<span class="visually-hidden"
                >${$t({defaultMessage: "Search settings"})}</span
            ><input
                type="text"
                placeholder=${$t({defaultMessage: "Search"})}
                autocomplete="off"
                spellcheck="false"
                .value=${live(settings_state.query)}
                @input=${({currentTarget: input}: Event) => {
                    if (input instanceof HTMLInputElement) {
                        settings_state.query = input.value;
                        redraw();
                    }
                }}
        /></label>
        <ul @keydown=${move_between_sections}>
            ${sections.map(
                ({section_id, name, icon_name}) =>
                    html`<li>
                        <button
                            type="button"
                            title=${name}
                            aria-current=${ifDefined(
                                section_id === current?.section_id ? "page" : undefined,
                            )}
                            @click=${() => {
                                show_section(section_id);
                                redraw();
                            }}
                        >
                            ${render_settings_icon(icon_name)}<span>${name}</span>
                        </button>
                    </li>`,
            )}
        </ul>
        ${active === undefined ? nothing : render_organization_settings_link(active)}
    </nav>`;
}

function render_organization_settings_link(organization: OrganizationSnapshot): TemplateResult {
    const {organization_id} = organization;
    const label = $t(
        {defaultMessage: "{name} settings"},
        {name: organization_ui.get_display_name(organization)},
    );
    return html`<footer>
        <button
            type="button"
            title=${label}
            @click=${() => {
                actions.run_in_background(commands.open_organization_settings(organization_id));
            }}
        >
            ${render_settings_icon("external-link")}<span>${label}</span>
        </button>
    </footer>`;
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

function render_search_results(sections: Section[], query: string): TemplateResult {
    const results = get_matching_sections(sections, query);
    if (results.length === 0) {
        return html`<section>
            <p>${get_no_results_text(query)}</p>
        </section>`;
    }
    return html`${results.map(
        (section) =>
            html`<section aria-label=${section.name}>
                <h2>${section.name}</h2>
                ${section.groups.map((group) => render_group_content(group))}
            </section>`,
    )}`;
}

function get_matching_sections(sections: Section[], query: string): Section[] {
    const wanted_words = query.toLowerCase().split(/\s+/);
    return sections
        .map((section) => ({
            ...section,
            groups: section.groups
                .map(({note: _, footer, ...group}) => ({
                    ...group,
                    ...(footer !== undefined && {footer}),
                    rows: group.rows.filter(({label, search_text = ""}) => {
                        const text = [label, search_text, group.title, section.name]
                            .join(" ")
                            // These mark where a name starts and ends in a text.
                            .replaceAll(/[\u{2068}\u{2069}]/gu, "")
                            .toLowerCase();
                        return wanted_words.every((word) => text.includes(word));
                    }),
                }))
                .filter(({rows}) => rows.length > 0),
        }))
        .filter(({groups}) => groups.length > 0);
}

function render_section_content({groups}: Section): TemplateResult {
    return html`<section>${groups.map((group) => render_group_content(group))}</section>`;
}

function render_group_content({
    title,
    is_title_hidden = false,
    rows,
    footer,
    note,
}: Group): TemplateResult {
    return html`<div class="settings-group" role="group" aria-label=${title}>
        ${is_title_hidden ? nothing : html`<h3>${title}</h3>`}${rows.map(
            ({content}) => content,
        )}${footer ?? nothing}${note === undefined ? nothing : html`<p class="note">${note}</p>`}
    </div>`;
}
