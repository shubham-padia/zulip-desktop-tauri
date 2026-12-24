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

import * as actions from "./actions.ts";
import * as commands from "./commands.ts";
import * as connection_mark from "./connection_mark.ts";
import * as errors from "./errors.ts";
import {$t} from "./i18n.ts";
import {render_icon} from "./icons.ts";
import * as organization_ui from "./organization_ui.ts";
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
export function get_usual_loading_time_left({organization_id}: OrganizationSnapshot): number {
    const since = loading_since.get(organization_id) ?? performance.now();
    return Math.max(0, since + LONGEST_USUAL_LOADING_MS - performance.now());
}

export function render_loading_page(organization: OrganizationSnapshot): TemplateResult {
    const {organization_id} = organization;
    const name = organization_ui.get_display_name(organization);
    const is_slow = get_usual_loading_time_left(organization) === 0;
    const slow_text = is_slow ? $t({defaultMessage: "This is taking longer than usual."}) : nothing;
    return html`<main tabindex="-1" class="page is-loading" aria-labelledby="loading-title">
        ${render_icon("loader-circle", {is_spinning: true})}
        <p id="loading-title">${$t({defaultMessage: "Loading {name}"}, {name})}</p>
        <div class="slow-loading">
            <p role="status">${slow_text}</p>
            ${
                is_slow
                    ? html`<button
                          type="button"
                          class="button"
                          @click=${() => {
                              loading_since.delete(organization_id);
                              actions.run_in_background(commands.reload_page(organization_id));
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

export function get_connection_problem_title(organization: OrganizationSnapshot): string {
    const {connection} = organization;
    if (connection.type !== "failed") {
        return "";
    }
    switch (connection.problem) {
        case "no_certificates":
        case "proxy_unsupported":
        case "unusable_enterprise_config": {
            const mark = connection_mark.get_connection_mark(connection);
            assert(mark !== null);
            return mark.title;
        }
        default:
            return get_explanation(organization, connection.problem).title;
    }
}

export function render_connection_problem_page(
    organization: OrganizationSnapshot,
    problem: PageProblem,
    next_attempt: number | null,
    {settings: {settings}}: Snapshot,
): TemplateResult {
    const {title, text, reason, offers_network_settings} = get_explanation(
        organization,
        problem,
        settings.proxy_mode,
    );
    const login_site_problem =
        typeof problem === "object" && "login_site" in problem ? problem.login_site : null;
    const is_login_site_retried =
        login_site_problem !== null &&
        "unreachable" in login_site_problem &&
        login_site_problem.unreachable.is_retried;
    // The button then opens the organization again, also while the app tries to
    // reach the site to log in.
    const can_reload = problem === "unresponsive" || login_site_problem !== null;
    // The app never gives up a page that doesn't respond by itself, because the
    // user could lose what they were writing.
    const only_user_retries = can_reload && !is_login_site_retried;
    // The button keeps the focus while it is turned off.
    const is_trying = next_attempt === null && !can_reload;
    return render_problem_page(
        organization,
        {title, text},
        html`${reason ? html`<p class="soft links">${reason}</p>` : nothing}
            <p class="retry soft">
                ${only_user_retries ? nothing : get_next_try_text(organization.organization_id)}
            </p>
            <div class="buttons">
                <button
                    type="button"
                    class="button is-primary"
                    aria-disabled=${ifDefined(is_trying ? "true" : undefined)}
                    @click=${() => {
                        if (!is_trying) {
                            actions.run_in_background(
                                commands.retry_connection(organization.organization_id),
                            );
                        }
                    }}
                >
                    ${can_reload ? $t({defaultMessage: "Reload"}) : $t({defaultMessage: "Try now"})}</button
                >${offers_network_settings ? render_network_settings_button({is_primary: false}) : nothing}
            </div>`,
    );
}

// The text belongs to the page, so that a screen reader says it as soon as the user
// opens the organization.
function render_problem_page(
    organization: OrganizationSnapshot,
    {title, text}: {title: string; text: string},
    content: TemplateResult,
): TemplateResult {
    return html`<main
        tabindex="-1"
        class="page is-problem"
        aria-labelledby="organization-name problem-title"
        aria-describedby="problem-text"
    >
        ${render_page_header(organization)}
        <div class="card">
            <h1 id="problem-title">${title}</h1>
            <p id="problem-text">${text}</p>
            ${content}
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
export function render_unusable_enterprise_config_page(
    organization: OrganizationSnapshot,
): TemplateResult {
    return render_problem_page(
        organization,
        {
            title: $t({defaultMessage: "Can't use your administrator's settings"}),
            text: errors.get_unusable_enterprise_config_text(),
        },
        html`<div class="buttons">${render_restart_button()}</div>`,
    );
}

// Trying again doesn't help, because the app looks for certificates only when it
// starts.
export function render_no_certificates_page(organization: OrganizationSnapshot): TemplateResult {
    return render_problem_page(
        organization,
        {
            title: $t({defaultMessage: "This computer has no certificates"}),
            text: $t({
                defaultMessage:
                    "Install the package ca-certificates to connect securely, and then restart Zulip.",
            }),
        },
        html`<div class="buttons">${render_restart_button()}</div>`,
    );
}

// The app connects to nothing until it starts with a proxy that it can use.
export function render_proxy_problem_page(
    organization: OrganizationSnapshot,
    {needs_restart, proxy_problem, settings}: Snapshot,
): TemplateResult {
    const is_solved =
        needs_restart && (proxy_problem === null || !prevents_connections(proxy_problem));
    const problem = {
        title: $t({defaultMessage: "Can't use your proxy settings"}),
        text: settings.locked.includes("proxy_mode")
            ? $t({
                  defaultMessage:
                      "This system can't follow what your administrator chose, so Zulip didn't connect.",
              })
            : $t({
                  defaultMessage:
                      "This system can't follow them, so Zulip didn't connect. Change them in the network settings.",
              }),
    };
    const solution = {
        title: $t({defaultMessage: "Restart to connect"}),
        text: $t({defaultMessage: "Zulip uses your new proxy settings after it restarts."}),
    };
    return render_problem_page(
        organization,
        is_solved ? solution : problem,
        html`<div class="buttons">
            ${is_solved ? render_restart_button() : nothing}${render_network_settings_button({is_primary: !is_solved})}
        </div>`,
    );
}

// A text that is too long loses its end, also in a language with another
// direction.
function render_page_header(organization: OrganizationSnapshot): TemplateResult {
    return html`<header class="page-header">
        ${organization_ui.render_organization_icon(organization)}<b
            id="organization-name"
            dir="auto"
            >${organization_ui.get_display_name(organization)}</b
        ><span class="address" dir="ltr">${organization_ui.get_display_url(organization.url)}</span>
    </header>`;
}

function render_restart_button(): TemplateResult {
    return html`<button
        type="button"
        class="button is-primary"
        @click=${() => {
            actions.run_in_background(commands.restart());
        }}
    >
        ${$t({defaultMessage: "Restart Zulip"})}
    </button>`;
}

function render_network_settings_button({is_primary}: {is_primary: boolean}): TemplateResult {
    return html`<button
        type="button"
        class="button ${is_primary ? "is-primary" : ""}"
        @click=${() => {
            actions.open_settings("network");
        }}
    >
        ${$t({defaultMessage: "Network settings"})}
    </button>`;
}

function get_explanation(
    organization: OrganizationSnapshot,
    problem: PageProblem,
    proxy_mode?: Settings["proxy_mode"],
): Explanation {
    const {url} = organization;
    const name = organization_ui.get_display_name(organization);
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
                    {address: organization_ui.get_display_url(url)},
                ),
                reason: connection_mark.get_certificate_reason(problem.invalid_certificate),
                offers_network_settings: false,
            };
    }
}

// This doesn't name the site, because the user may never have heard of it.
function explain_login_site(name: string, problem: LoginSiteProblem): Explanation {
    const title = $t({defaultMessage: "Can't open the login page"});
    if ("invalid_certificate" in problem) {
        return {
            title,
            text: $t(
                {
                    defaultMessage:
                        "{name} uses another website to log in. The certificate of that website isn't valid, so Zulip didn't open it. Ask your organization's administrator to fix this.",
                },
                {name},
            ),
            reason: connection_mark.get_certificate_reason(problem.invalid_certificate),
            offers_network_settings: false,
        };
    }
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
}

function get_next_try_text(organization_id: OrganizationId): string {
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
