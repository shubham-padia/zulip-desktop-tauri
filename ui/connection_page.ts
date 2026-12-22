// What the app shows in the place of an organization's page that can't load.

import {type TemplateResult, html, nothing} from "lit-html";
import {ifDefined} from "lit-html/directives/if-defined.js";

import type {ConnectionProblem} from "../generated/ConnectionProblem.ts";
import type {OrganizationId} from "../generated/OrganizationId.ts";
import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";

import {open_settings, run} from "./actions.ts";
import * as commands from "./commands.ts";
import {certificate_reason} from "./connection.ts";
import {$t} from "./i18n.ts";
import {icon} from "./icons.ts";
import {display_url, organization_icon} from "./organization.ts";
import {redraw} from "./redraw.ts";

type Explanation = {
    title: string;
    text: string;
    reason?: string | null;
    // Whether a proxy could be the solution.
    offers_network_settings: boolean;
};

const LONGEST_USUAL_LOADING_MS = 15_000;

type Attempt = {next_attempt: number; seen_at: number; delay: number};

// These times are from `performance.now`, since the user can change the clock.
// When the app first drew each organization that is still loading.
const loading_since = new Map<OrganizationId, number>();
const attempts = new Map<OrganizationId, Attempt>();

export function follow_connections(organizations: OrganizationSnapshot[]): void {
    follow_loading(organizations);
    follow_attempts(organizations);
}

// Remembers how long each next attempt takes, while the clock is still the one
// that the app used for its time.
function follow_attempts(organizations: OrganizationSnapshot[]): void {
    const last_attempts = new Map(attempts);
    attempts.clear();
    for (const {organization_id, connection} of organizations) {
        if (connection.type !== "failed" || connection.next_attempt === null) {
            continue;
        }
        const {next_attempt} = connection;
        const last = last_attempts.get(organization_id);
        attempts.set(
            organization_id,
            last?.next_attempt === next_attempt
                ? last
                : {
                      next_attempt,
                      seen_at: performance.now(),
                      delay: next_attempt - Date.now(),
                  },
        );
    }
}

function follow_loading(organizations: OrganizationSnapshot[]): void {
    const loading = new Set(
        organizations
            .filter(({connection}) => connection.type === "loading")
            .map(({organization_id}) => organization_id),
    );
    for (const organization_id of loading_since.keys()) {
        if (!loading.has(organization_id)) {
            loading_since.delete(organization_id);
        }
    }
    for (const organization_id of loading) {
        if (!loading_since.has(organization_id)) {
            loading_since.set(organization_id, performance.now());
        }
    }
}

// How long until the page says that the organization is slow.
export function usual_loading_time_left({organization_id}: OrganizationSnapshot): number {
    const since = loading_since.get(organization_id) ?? performance.now();
    return Math.max(0, since + LONGEST_USUAL_LOADING_MS - performance.now());
}

export function loading_page(organization: OrganizationSnapshot): TemplateResult {
    const {name, organization_id} = organization;
    const is_slow = usual_loading_time_left(organization) === 0;
    const slow_text = is_slow ? $t({defaultMessage: "This is taking longer than usual."}) : nothing;
    return html`<main tabindex="-1" class="page is-loading">
        ${icon("loader-circle", {is_spinning: true})}
        <p>${$t({defaultMessage: "Loading {name}"}, {name})}</p>
        <div class="slow-loading">
            <p role="status">${slow_text}</p>
            ${
                is_slow
                    ? html`<button
                          type="button"
                          class="button"
                          @click=${() => {
                              loading_since.delete(organization_id);
                              run(commands.reload_page(organization_id));
                              redraw();
                          }}
                      >
                          ${$t({defaultMessage: "Reload"})}
                      </button>`
                    : nothing
            }
        </div>
    </main>`;
}

export function connection_problem_page(
    organization: OrganizationSnapshot,
    problem: ConnectionProblem,
    next_attempt: number | null,
): TemplateResult {
    const {name, url} = organization;
    const {title, text, reason, offers_network_settings} = explain(organization, problem);
    // The button keeps the focus while it is turned off.
    const is_trying = next_attempt === null;
    return html`<main tabindex="-1" class="page">
        <header class="page-header">
            ${organization_icon(organization)}<b dir="auto">${name}</b
            ><span class="address" dir="ltr">${display_url(url)}</span>
        </header>
        <div class="card">
            <h1>${title}</h1>
            <p>${text}</p>
            ${reason ? html`<p class="soft links">${reason}</p>` : nothing}
            <p class="retry soft">${next_attempt_text(organization.organization_id)}</p>
            <div class="buttons">
                <button
                    type="button"
                    class="button is-primary"
                    aria-disabled=${ifDefined(is_trying ? "true" : undefined)}
                    @click=${() => {
                        if (!is_trying) {
                            run(commands.retry_connection(organization.organization_id));
                        }
                    }}
                >
                    ${$t({defaultMessage: "Try now"})}</button
                >${
                    offers_network_settings
                        ? html`<button
                              type="button"
                              class="button"
                              @click=${() => {
                                  open_settings("network");
                              }}
                          >
                              ${$t({defaultMessage: "Network settings"})}
                          </button>`
                        : nothing
                }
            </div>
        </div>
    </main>`;
}

function explain({name, url}: OrganizationSnapshot, problem: ConnectionProblem): Explanation {
    if (!navigator.onLine) {
        return {
            title: $t({defaultMessage: "You're offline"}),
            text: $t({defaultMessage: "{name} will load when you're back online."}, {name}),
            offers_network_settings: true,
        };
    }
    switch (problem) {
        case "unreachable":
            return {
                title: $t({defaultMessage: "Can't connect"}),
                text: $t({
                    defaultMessage:
                        "The server may be down for a short time, it may have moved, or your network may need a proxy.",
                }),
                offers_network_settings: true,
            };
        case "server_error":
            return {
                title: $t({defaultMessage: "Server error"}),
                text: $t({
                    defaultMessage: "The server answered, but Zulip isn't working there right now.",
                }),
                offers_network_settings: false,
            };
        case "proxy_unsupported":
            return {
                title: $t({defaultMessage: "Can't use your proxy settings"}),
                text: $t({
                    defaultMessage:
                        "This system can't follow them, so Zulip didn't connect. Change them in the network settings.",
                }),
                offers_network_settings: true,
            };
        default:
            return {
                title: $t({defaultMessage: "Can't connect securely"}),
                text: $t(
                    {
                        defaultMessage:
                            "The certificate for {address} isn't valid, so Zulip didn't open it. Ask the server's administrator to fix this.",
                    },
                    {address: display_url(url)},
                ),
                reason: certificate_reason(problem.invalid_certificate),
                offers_network_settings: false,
            };
    }
}

function next_attempt_text(organization_id: OrganizationId): string {
    const attempt = attempts.get(organization_id);
    if (attempt === undefined) {
        return $t({defaultMessage: "Connecting…"});
    }
    const seconds = Math.max(
        1,
        Math.ceil((attempt.seen_at + attempt.delay - performance.now()) / 1000),
    );
    if (seconds > 90) {
        return $t(
            {
                defaultMessage:
                    "Trying again in {minutes, plural, one {# minute} other {# minutes}}.",
            },
            {minutes: Math.round(seconds / 60)},
        );
    }
    return $t(
        {defaultMessage: "Trying again in {seconds, plural, one {# second} other {# seconds}}."},
        {seconds},
    );
}
