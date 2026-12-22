// One line above whatever the window shows.

import {type TemplateResult, html, nothing} from "lit-html";

import type {OrganizationId} from "../generated/OrganizationId.ts";
import type {Snapshot} from "../generated/Snapshot.ts";

import {run} from "./actions.ts";
import * as commands from "./commands.ts";
import {save_error_text} from "./errors.ts";
import {$t} from "./i18n.ts";
import {icon} from "./icons.ts";
import {display_url} from "./organization.ts";
import {platform} from "./platform.ts";
import {redraw} from "./redraw.ts";

const FULL_SCREEN_NOTICE_MS = 3000;

let was_full_screen = false;
let is_full_screen_notice_shown = false;
let full_screen_timer: ReturnType<typeof setTimeout> | undefined;

// These come back the next time that the app starts.
const dismissed_organization_ids = new Set<OrganizationId>();

export function notice(snapshot: Snapshot): TemplateResult | typeof nothing {
    follow_full_screen(snapshot);
    if (snapshot.save_error !== null) {
        return html`<div class="notice is-error" role="alert">
            ${icon("exclamation-circle")}
            <p>${save_error_text(snapshot.save_error)}</p>
            <button
                type="button"
                class="button"
                @click=${() => {
                    run(commands.retry_unsaved_change());
                }}
            >
                ${$t({defaultMessage: "Try again"})}
            </button>
            ${close_button(() => {
                run(commands.dismiss_unsaved_change());
            })}
        </div>`;
    }
    if (is_full_screen_notice_shown) {
        return full_screen_notice();
    }
    // This is about one organization, so it belongs only above its page.
    return snapshot.view === "organization" ? outdated_server_notice(snapshot) : nothing;
}

// The keyboard shortcut to leave the full screen is easy to miss.
function follow_full_screen({is_full_screen}: Snapshot): void {
    if (is_full_screen === was_full_screen) {
        return;
    }
    was_full_screen = is_full_screen;
    is_full_screen_notice_shown = is_full_screen;
    clearTimeout(full_screen_timer);
    if (is_full_screen) {
        full_screen_timer = setTimeout(hide_full_screen_notice, FULL_SCREEN_NOTICE_MS);
    }
}

function hide_full_screen_notice(): void {
    is_full_screen_notice_shown = false;
    redraw();
}

function full_screen_notice(): TemplateResult {
    return html`<div class="notice" role="status">
        <p>
            ${$t(
                {defaultMessage: "Press {shortcut} to exit full screen."},
                {shortcut: platform() === "macos" ? "⌃⌘F" : "F11"},
            )}
        </p>
        ${close_button(hide_full_screen_notice)}
    </div>`;
}

function outdated_server_notice({
    organizations,
    active_organization_id,
}: Snapshot): TemplateResult | typeof nothing {
    const active = organizations.find((each) => each.organization_id === active_organization_id);
    if (
        active === undefined ||
        active.outdated_version === null ||
        active.connection.type === "loading" ||
        active.connection.type === "failed" ||
        dismissed_organization_ids.has(active.organization_id)
    ) {
        return nothing;
    }
    return html`<div class="notice" role="status">
        <p>
            ${$t(
                {
                    defaultMessage:
                        "{address} runs an outdated Zulip Server version {version}. It may not fully work in this app.",
                },
                {address: display_url(active.url), version: active.outdated_version},
            )}
        </p>
        ${close_button(() => {
            dismissed_organization_ids.add(active.organization_id);
            redraw();
        })}
    </div>`;
}

function close_button(on_click: () => void): TemplateResult {
    const label = $t({defaultMessage: "Close"});
    return html`<button
        type="button"
        class="notice-close"
        title=${label}
        aria-label=${label}
        @click=${on_click}
    >
        ${icon("close")}
    </button>`;
}
