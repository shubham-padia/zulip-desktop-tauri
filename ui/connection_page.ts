// What the app shows in the place of an organization's page that can't load.

import {type TemplateResult, html, nothing} from "lit-html";
import {ifDefined} from "lit-html/directives/if-defined.js";
import assert from "minimalistic-assert";

import type {ConnectionProblem} from "../generated/ConnectionProblem.ts";
import type {LoginSiteProblem} from "../generated/LoginSiteProblem.ts";
import type {OrganizationId} from "../generated/OrganizationId.ts";
import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";
import type {ProxyProblem} from "../generated/ProxyProblem.ts";
import type {Settings} from "../generated/Settings.ts";
import type {Snapshot} from "../generated/Snapshot.ts";

import {open_settings, run} from "./actions.ts";
import * as commands from "./commands.ts";
import {certificate_reason, connection_mark} from "./connection.ts";
import {unusable_enterprise_config_text} from "./errors.ts";
import {$t} from "./i18n.ts";
import {icon} from "./icons.ts";
import {display_name, display_url, organization_icon} from "./organization.ts";
import {redraw} from "./redraw.ts";

type PageProblem = Exclude<
    ConnectionProblem,
    "no_certificates" | "proxy_unsupported" | "unusable_enterprise_config"
>;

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
    const {organization_id} = organization;
    const name = display_name(organization);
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

export function connection_problem_title(organization: OrganizationSnapshot): string {
    const {connection} = organization;
    if (connection.type !== "failed") {
        return "";
    }
    switch (connection.problem) {
        case "no_certificates":
        case "proxy_unsupported":
        case "unusable_enterprise_config": {
            const mark = connection_mark(connection);
            assert(mark !== null);
            return mark.title;
        }
        default:
            return explain(organization, connection.problem).title;
    }
}

export function connection_problem_page(
    organization: OrganizationSnapshot,
    problem: PageProblem,
    next_attempt: number | null,
    {settings: {settings}}: Snapshot,
): TemplateResult {
    const {title, text, reason, offers_network_settings} = explain(
        organization,
        problem,
        settings.proxy_mode,
    );
    // The app never gives up a page that doesn't respond by itself, because the
    // user could lose what they were writing.
    const only_user_retries =
        problem === "unresponsive" || (typeof problem === "object" && "login_site" in problem);
    // The button keeps the focus while it is turned off.
    const is_trying = next_attempt === null && !only_user_retries;
    return html`<main tabindex="-1" class="page">
        ${page_header(organization)}
        <div class="card">
            <h1>${title}</h1>
            <p>${text}</p>
            ${reason ? html`<p class="soft links">${reason}</p>` : nothing}
            <p class="retry soft">
                ${only_user_retries ? nothing : next_attempt_text(organization.organization_id)}
            </p>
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
                    ${only_user_retries ? $t({defaultMessage: "Reload"}) : $t({defaultMessage: "Try now"})}</button
                >${offers_network_settings ? network_settings_button({is_primary: false}) : nothing}
            </div>
        </div>
    </main>`;
}

function prevents_connections(problem: ProxyProblem): boolean {
    switch (problem) {
        case "pac_unsupported":
        case "direct_unsupported":
        case "no_usable_server":
        case "no_https_server":
            return true;
        case "https_skips_server":
        case "http_skips_server":
        case "bypass_unsupported":
            return false;
        default:
            return true;
    }
}

// Only the administrator can repair the file, and the app reads it only when it
// starts.
export function unusable_enterprise_config_page(
    organization: OrganizationSnapshot,
): TemplateResult {
    return html`<main tabindex="-1" class="page">
        ${page_header(organization)}
        <div class="card">
            <h1>${$t({defaultMessage: "Can't use your administrator's settings"})}</h1>
            <p>${unusable_enterprise_config_text()}</p>
            <div class="buttons">${restart_button()}</div>
        </div>
    </main>`;
}

// Trying again doesn't help, because the app looks for certificates only when it
// starts.
export function no_certificates_page(organization: OrganizationSnapshot): TemplateResult {
    return html`<main tabindex="-1" class="page">
        ${page_header(organization)}
        <div class="card">
            <h1>${$t({defaultMessage: "This computer has no certificates"})}</h1>
            <p>
                ${$t({
                    defaultMessage:
                        "Install the package ca-certificates to connect securely, and then restart Zulip.",
                })}
            </p>
            <div class="buttons">${restart_button()}</div>
        </div>
    </main>`;
}

// The app connects to nothing until it starts with a proxy that it can use.
export function proxy_problem_page(
    organization: OrganizationSnapshot,
    {needs_restart, proxy_problem, settings}: Snapshot,
): TemplateResult {
    const is_solved =
        needs_restart && (proxy_problem === null || !prevents_connections(proxy_problem));
    return html`<main tabindex="-1" class="page">
        ${page_header(organization)}
        <div class="card">
            ${
                is_solved
                    ? html`<h1>${$t({defaultMessage: "Restart to connect"})}</h1>
                          <p>
                              ${$t({
                                  defaultMessage:
                                      "Zulip uses your new proxy settings after it restarts.",
                              })}
                          </p>`
                    : html`<h1>${$t({defaultMessage: "Can't use your proxy settings"})}</h1>
                          <p>
                              ${
                                  settings.locked.includes("proxy_mode")
                                      ? $t({
                                            defaultMessage:
                                                "This system can't follow what your administrator chose, so Zulip didn't connect.",
                                        })
                                      : $t({
                                            defaultMessage:
                                                "This system can't follow them, so Zulip didn't connect. Change them in the network settings.",
                                        })
                              }
                          </p>`
            }
            <div class="buttons">
                ${is_solved ? restart_button() : nothing}${network_settings_button({is_primary: !is_solved})}
            </div>
        </div>
    </main>`;
}

// A text that is too long loses its end, also in a language with another
// direction.
function page_header(organization: OrganizationSnapshot): TemplateResult {
    return html`<header class="page-header">
        ${organization_icon(organization)}<b dir="auto">${display_name(organization)}</b
        ><span class="address" dir="ltr">${display_url(organization.url)}</span>
    </header>`;
}

function restart_button(): TemplateResult {
    return html`<button
        type="button"
        class="button is-primary"
        @click=${() => {
            run(commands.restart());
        }}
    >
        ${$t({defaultMessage: "Restart Zulip"})}
    </button>`;
}

function network_settings_button({is_primary}: {is_primary: boolean}): TemplateResult {
    return html`<button
        type="button"
        class="button ${is_primary ? "is-primary" : ""}"
        @click=${() => {
            open_settings("network");
        }}
    >
        ${$t({defaultMessage: "Network settings"})}
    </button>`;
}

function explain(
    organization: OrganizationSnapshot,
    problem: PageProblem,
    proxy_mode?: Settings["proxy_mode"],
): Explanation {
    const {url} = organization;
    const name = display_name(organization);
    if (problem === "crashed") {
        return {
            title: $t({defaultMessage: "Stopped working"}),
            text: $t({defaultMessage: "The page of {name} stopped working."}, {name}),
            offers_network_settings: false,
        };
    }
    if (problem === "unresponsive") {
        return {
            title: $t({defaultMessage: "Not responding"}),
            text: $t(
                {
                    defaultMessage:
                        "The page of {name} isn't responding. You can wait, or reload it and lose unsaved changes.",
                },
                {name},
            ),
            offers_network_settings: false,
        };
    }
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
                text:
                    proxy_mode === "manual"
                        ? $t({
                              defaultMessage:
                                  "The server may be down for a short time, it may have moved, or your proxy settings may be wrong.",
                          })
                        : $t({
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
        default:
            if ("login_site" in problem) {
                return explain_login_site(name, problem.login_site);
            }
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

// This doesn't name the site, because the user may never have heard of it.
function explain_login_site(name: string, problem: LoginSiteProblem): Explanation {
    const title = $t({defaultMessage: "Can't open the login page"});
    switch (problem) {
        case "unreachable":
            return {
                title,
                text: $t(
                    {
                        defaultMessage:
                            "{name} uses another website to log in, and that website doesn't answer. It may be down for a short time, or it may only work in your organization's network.",
                    },
                    {name},
                ),
                offers_network_settings: true,
            };
        case "server_error":
            return {
                title,
                text: $t(
                    {
                        defaultMessage:
                            "{name} uses another website to log in, and that website isn't working right now.",
                    },
                    {name},
                ),
                offers_network_settings: false,
            };
        default:
            return {
                title,
                text: $t(
                    {
                        defaultMessage:
                            "{name} uses another website to log in. The certificate of that website isn't valid, so Zulip didn't open it. Ask your organization's administrator to fix this.",
                    },
                    {name},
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
