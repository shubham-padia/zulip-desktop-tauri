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
// A video first makes the window cover the screen, and then says so.
const FULL_SCREEN_NOTICE_DELAY_MS = 500;

type StatusNotice = {text: string; close: () => void};

let was_full_screen = false;
let is_full_screen_notice_shown = false;
let full_screen_timer: ReturnType<typeof setTimeout> | undefined;

// These come back the next time that the app starts.
const dismissed_organization_ids = new Set<OrganizationId>();
let is_new_login_notice_dismissed = false;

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
    const status = status_notice(snapshot);
    return status === null ? nothing : status_template(status);
}

// What a screen reader says about a notice that is no alert.
export function notice_announcement(snapshot: Snapshot): string {
    return snapshot.save_error === null ? (status_notice(snapshot)?.text ?? "") : "";
}

function status_notice(snapshot: Snapshot): StatusNotice | null {
    if (is_full_screen_notice_shown) {
        return full_screen_notice();
    }
    // These are about one organization, so they belong only above its page.
    return snapshot.view === "organization"
        ? (new_login_notice(snapshot) ?? outdated_server_notice(snapshot))
        : null;
}

function status_template({text, close}: StatusNotice): TemplateResult {
    return html`<div class="notice">
        <p>${text}</p>
        ${close_button(close)}
    </div>`;
}

// The keyboard shortcut to leave the full screen is easy to miss.
function follow_full_screen({is_full_screen}: Snapshot): void {
    if (is_full_screen === was_full_screen) {
        return;
    }
    was_full_screen = is_full_screen;
    is_full_screen_notice_shown = false;
    clearTimeout(full_screen_timer);
    if (is_full_screen) {
        full_screen_timer = setTimeout(show_full_screen_notice, FULL_SCREEN_NOTICE_DELAY_MS);
    }
}

function show_full_screen_notice(): void {
    is_full_screen_notice_shown = true;
    full_screen_timer = setTimeout(hide_full_screen_notice, FULL_SCREEN_NOTICE_MS);
    redraw();
}

function hide_full_screen_notice(): void {
    is_full_screen_notice_shown = false;
    redraw();
}

function full_screen_notice(): StatusNotice {
    return {
        text: $t(
            {defaultMessage: "Press {shortcut} to exit full screen."},
            {shortcut: platform() === "macos" ? "⌃⌘F" : "F11"},
        ),
        close: hide_full_screen_notice,
    };
}

// The web view of the system can't use the logins of zulip-desktop.
function new_login_notice({
    organizations,
    active_organization_id,
    imported_organization_ids,
}: Snapshot): StatusNotice | null {
    const active = organizations.find((each) => each.organization_id === active_organization_id);
    if (
        is_new_login_notice_dismissed ||
        active?.connection.type !== "logged_out" ||
        !imported_organization_ids.includes(active.organization_id)
    ) {
        return null;
    }
    return {
        text: $t({
            defaultMessage:
                "This is the new Zulip desktop app. Log in once more to each of your organizations.",
        }),
        close() {
            is_new_login_notice_dismissed = true;
            redraw();
        },
    };
}

function outdated_server_notice({
    organizations,
    active_organization_id,
}: Snapshot): StatusNotice | null {
    const active = organizations.find((each) => each.organization_id === active_organization_id);
    if (
        active === undefined ||
        active.outdated_version === null ||
        active.connection.type === "loading" ||
        active.connection.type === "failed" ||
        dismissed_organization_ids.has(active.organization_id)
    ) {
        return null;
    }
    return {
        text: $t(
            {
                defaultMessage:
                    "{address} runs an outdated Zulip Server version {version}. It may not fully work in this app.",
            },
            {address: display_url(active.url), version: active.outdated_version},
        ),
        close() {
            dismissed_organization_ids.add(active.organization_id);
            redraw();
        },
    };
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
