// The rail on the left: the organizations, and buttons for the whole app.

import {type TemplateResult, html, nothing, render} from "lit-html";
import {ifDefined} from "lit-html/directives/if-defined.js";
import {repeat} from "lit-html/directives/repeat.js";

import type {OrganizationId} from "../generated/OrganizationId.ts";
import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";
import type {Snapshot} from "../generated/Snapshot.ts";

import {run} from "./actions.ts";
import * as commands from "./commands.ts";
import {connection_mark} from "./connection.ts";
import {$t} from "./i18n.ts";
import {icon} from "./icons.ts";
import {organization_icon} from "./organization.ts";
import {platform} from "./platform.ts";

// The organizations after these have no shortcut.
const LAST_SHORTCUT = 9;

const element = document.createElement("nav");
element.className = "rail";

let shown_organization_id: OrganizationId | null = null;

export function initialize_rail(): HTMLElement {
    element.ariaLabel = $t({defaultMessage: "Organizations"});
    return element;
}

export function render_rail(snapshot: Snapshot): void {
    const {active_organization_id} = snapshot;
    render(rail_template(snapshot), element);
    if (active_organization_id !== shown_organization_id) {
        shown_organization_id = active_organization_id;
        element.querySelector('.org[aria-current="page"]')?.scrollIntoView({block: "nearest"});
    }
}

function rail_template(snapshot: Snapshot): TemplateResult {
    const {organizations, active_organization_id} = snapshot;

    return html`<div class="org-list">
        ${repeat(
            organizations,
            ({organization_id}) => organization_id,
            (organization, index) =>
                organization_button(
                    organization,
                    index,
                    organization.organization_id === active_organization_id,
                ),
        )}
    </div>`;
}

function organization_button(
    organization: OrganizationSnapshot,
    index: number,
    is_current: boolean,
): TemplateResult {
    const {organization_id, name, unread_count, connection} = organization;
    const digit = index < LAST_SHORTCUT ? index + 1 : null;
    return html`<button
        type="button"
        class="org ${connection.type === "failed" ? "has-problem" : ""}"
        title=${name}
        aria-label=${organization_label(organization)}
        aria-current=${ifDefined(is_current ? "page" : undefined)}
        aria-keyshortcuts=${ifDefined(digit === null ? undefined : spoken_shortcut(digit))}
        @click=${() => {
            run(commands.activate_organization(organization_id));
        }}
        @contextmenu=${(event: MouseEvent) => {
            event.preventDefault();
            run(commands.open_organization_menu(organization_id, menu_position(event)));
        }}
    >
        <span class="org-cell">${organization_icon(organization)}${problem_mark(organization)}</span
        >${
            unread_count > 0
                ? html`<span class="count">${short_count(unread_count)}</span>`
                : nothing
        }<span class="org-shortcut">${digit === null ? "" : shown_shortcut(digit)}</span>
    </button>`;
}

// The menu opens at the mouse pointer, unless the user pressed a key. WebKitGTK
// then also says that it was the right button, but not that it is down. On
// Windows, that button is up again by now, and the event has its place.
function menu_position({buttons, clientX, clientY}: MouseEvent): [number, number] | null {
    return buttons === 0 ? [clientX, clientY] : null;
}

function organization_label({name, unread_count, connection}: OrganizationSnapshot): string {
    const mark = connection_mark(connection);
    if (mark !== null) {
        const problem = mark.description;
        return unread_count > 0
            ? $t(
                  {defaultMessage: "{name}, {problem}, {unread_count, number} unread"},
                  {name, problem, unread_count},
              )
            : $t({defaultMessage: "{name}, {problem}"}, {name, problem});
    }
    return unread_count > 0
        ? $t({defaultMessage: "{name}, {unread_count, number} unread"}, {name, unread_count})
        : name;
}

function problem_mark({connection}: OrganizationSnapshot): TemplateResult | typeof nothing {
    if (connection_mark(connection) === null) {
        return nothing;
    }
    const is_logged_out = connection.type === "logged_out";
    return html`<span class="org-problem ${is_logged_out ? "is-logged-out" : ""}"
        >${icon(is_logged_out ? "log-in" : "exclamation-circle")}</span
    >`;
}

function shown_shortcut(digit: number): string {
    return platform() === "macos" ? `⌘${digit}` : `Ctrl+${digit}`;
}

// The label of the button hides the text above from screen readers. This has
// the names of the keys that ARIA defines.
function spoken_shortcut(digit: number): string {
    return platform() === "macos" ? `Meta+${digit}` : `Control+${digit}`;
}

function short_count(count: number): string {
    return count > 999 ? `${Math.floor(count / 1000)}K+` : String(count);
}
