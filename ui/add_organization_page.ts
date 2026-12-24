// The page to add an organization. It is also the first page of a new user.

import {type TemplateResult, html, nothing} from "lit-html";
import {ifDefined} from "lit-html/directives/if-defined.js";
import {live} from "lit-html/directives/live.js";
import assert from "minimalistic-assert";

import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";
import type {ServerInfo} from "../generated/ServerInfo.ts";
import type {Snapshot} from "../generated/Snapshot.ts";

import * as actions from "./actions.ts";
import * as commands from "./commands.ts";
import * as errors from "./errors.ts";
import {$t, $t_html} from "./i18n.ts";
import {render_icon} from "./icons.ts";
import * as organization_ui from "./organization_ui.ts";
import {redraw} from "./redraw.ts";

const ZULIP_CLOUD_URL = "https://zulipchat.com";
const NEW_ORGANIZATION_URL = "https://zulip.com/new/";
// How long the user has to stop typing before the app asks the server.
const LOOKUP_DELAY_MS = 500;

type Problem = {text: string | TemplateResult; organization_id?: string};

type Status =
    | {type: "typing"}
    | {type: "found"; info: ServerInfo}
    | {type: "connecting"; found: ServerInfo | undefined}
    | {type: "failed"; problem: Problem};

let address = "";
let status: Status = {type: "typing"};
// Whether an administrator chose the proxy.
let is_proxy_locked = false;
let lookup_timer: ReturnType<typeof setTimeout> | undefined;
// An answer counts only if nothing happened since the question.
let last_question = 0;

export function reset_add_organization_page(): void {
    address = "";
    set_status({type: "typing"});
}

function set_status(new_status: Status): number {
    clearTimeout(lookup_timer);
    status = new_status;
    last_question += 1;
    return last_question;
}

export function render_add_organization_page({organizations, settings}: Snapshot): TemplateResult {
    is_proxy_locked = settings.locked.includes("proxy_mode");
    const is_first = organizations.length === 0;
    const is_connecting = status.type === "connecting";
    const has_failed = status.type === "failed";
    return html`<main tabindex="-1" class="page">
        ${is_first ? nothing : render_page_header()}
        <div class="card">
            <h1>
                ${
                    is_first
                        ? $t({defaultMessage: "Welcome to Zulip"})
                        : $t({defaultMessage: "Connect to an organization"})
                }
            </h1>
            ${
                is_first
                    ? html`<p class="soft">
                          ${$t({defaultMessage: "Connect to your organization to get started."})}
                      </p>`
                    : nothing
            }
            <form novalidate @submit=${handle_submit}>
                <label for="organization-url">${$t({defaultMessage: "Organization URL"})}</label
                ><input
                    class="field"
                    dir="ltr"
                    id="organization-url"
                    placeholder="your-org.zulipchat.com"
                    autocomplete="off"
                    autocapitalize="off"
                    spellcheck="false"
                    .value=${live(address)}
                    aria-invalid=${ifDefined(has_failed ? "true" : undefined)}
                    aria-describedby="organization-url-description"
                    ?readonly=${is_connecting}
                    @input=${handle_address_input}
                />
                <div id="organization-url-description">${render_description(organizations)}</div>
                <div class="buttons">
                    <button class="button is-primary" ?disabled=${is_connecting}>
                        ${
                            is_connecting
                                ? $t({defaultMessage: "Connecting…"})
                                : $t({defaultMessage: "Connect"})
                        }</button
                    >${
                        is_first && !is_connecting
                            ? nothing
                            : html`<button
                                  type="button"
                                  class="button"
                                  @click=${() => {
                                      if (is_first) {
                                          stop_connecting({type: "typing"});
                                      } else {
                                          close_add_organization_page();
                                      }
                                  }}
                              >
                                  ${$t({defaultMessage: "Cancel"})}
                              </button>`
                    }
                </div>
            </form>
            ${render_links()}
        </div>
    </main>`;
}

export function close_add_organization_page(): void {
    // This also stops an attempt to connect.
    reset_add_organization_page();
    actions.run_in_background(commands.show_view("organization"));
}

// What a screen reader says while the user stays in the form.
export function get_add_organization_announcement(): string {
    if (status.type === "connecting") {
        return $t({defaultMessage: "Connecting…"});
    }
    if (status.type === "found") {
        const {name, url} = status.info;
        return `${name} ${organization_ui.get_display_url(url)}`;
    }
    return "";
}

function render_page_header(): TemplateResult {
    return html`<header class="page-header">
        <button
            type="button"
            class="header-back"
            title=${$t({defaultMessage: "Back (Esc)"})}
            aria-label=${$t({defaultMessage: "Back to your organization"})}
            @click=${close_add_organization_page}
        >
            ${render_icon("arrow-left")}</button
        ><b>${$t({defaultMessage: "Add organization"})}</b>
    </header>`;
}

function render_description(organizations: OrganizationSnapshot[]): TemplateResult {
    if (status.type === "failed") {
        return render_problem(status.problem, organizations);
    }
    const info = status.type === "found" ? status.info : undefined;
    const found = status.type === "connecting" ? status.found : info;
    if (found !== undefined) {
        return html`<div class="found-org">
            ${organization_ui.render_organization_icon(found)}<span
                ><b><bdi>${found.name}</bdi></b
                ><span class="soft">${organization_ui.get_display_url(found.url)}</span></span
            >
        </div>`;
    }
    return html`<p class="hint soft">
        ${$t({
            defaultMessage: "A Zulip Cloud organization needs only its name, such as fernwood.",
        })}
    </p>`;
}

function render_problem(
    {text, organization_id}: Problem,
    organizations: OrganizationSnapshot[],
): TemplateResult {
    const existing = organizations.find((each) => each.organization_id === organization_id);
    return html`<p class="field-error" role="alert">
        ${render_icon("exclamation-circle")}<span
            >${
                existing === undefined
                    ? text
                    : html`${$t(
                              {defaultMessage: "You're already connected to {name}."},
                              {name: organization_ui.get_display_name(existing)},
                          )}
                          <button
                              type="button"
                              class="link"
                              @click=${() => {
                                  actions.run_in_background(
                                      commands.activate_organization(existing.organization_id),
                                  );
                              }}
                          >
                              ${$t({defaultMessage: "Open it"})}
                          </button>
                          <button
                              type="button"
                              class="link"
                              @click=${() => {
                                  void add_account(existing.organization_id);
                              }}
                          >
                              ${$t({defaultMessage: "Add another account"})}
                          </button>`
            }</span
        >
    </p>`;
}

// Each server only knows its own accounts.
function get_accounts_url(): string {
    const server_url = status.type === "found" ? status.info.url : ZULIP_CLOUD_URL;
    return new URL("/accounts/find/", server_url).href;
}

function render_links(): TemplateResult {
    return html`<p class="links soft">
            ${$t_html(
                {
                    defaultMessage:
                        "<z-accounts-link>Find your accounts by email</z-accounts-link> or <z-new-organization-link>create an organization</z-new-organization-link>",
                },
                {
                    "z-accounts-link": (content) =>
                        render_external_link(get_accounts_url(), content),
                    "z-new-organization-link": (content) =>
                        render_external_link(NEW_ORGANIZATION_URL, content),
                },
            )}
        </p>
        <p class="links soft">
            ${$t({defaultMessage: "Behind a proxy?"})}
            <button
                type="button"
                class="link"
                @click=${() => {
                    actions.open_settings("network");
                }}
            >
                ${$t({defaultMessage: "Network settings"})}
            </button>
        </p>`;
}

function render_external_link(url: string, content: unknown): TemplateResult {
    return html`<a class="link" href=${url} target="_blank" rel="noreferrer">${content}</a>`;
}

function handle_address_input({currentTarget: input}: Event): void {
    assert(input instanceof HTMLInputElement);
    address = input.value;
    set_status({type: "typing"});
    if (address.trim() !== "") {
        lookup_timer = setTimeout(() => {
            void show_preview();
        }, LOOKUP_DELAY_MS);
    }
    redraw();
}

async function show_preview(): Promise<void> {
    const question = set_status({type: "typing"});
    try {
        const info = await commands.find_organization(address);
        if (question === last_question) {
            set_status({type: "found", info});
            redraw();
        }
    } catch {
        // The user could still be typing, so this is no time for an error.
    }
}

async function handle_submit(event: Event): Promise<void> {
    event.preventDefault();
    if (status.type === "connecting") {
        return;
    }
    const found = status.type === "found" ? status.info : undefined;
    const question = set_status({type: "connecting", found});
    redraw();
    try {
        const info = found ?? (await commands.find_organization(address));
        // The user can stop until here.
        if (question === last_question) {
            await commands.add_organization(info, address);
        }
    } catch (error) {
        if (question === last_question) {
            stop_connecting({type: "failed", problem: get_problem_from_error(error)});
        }
    }
}

async function add_account(organization_id: string): Promise<void> {
    // This also takes the button away, so that a double click adds only one.
    const question = set_status({type: "connecting", found: undefined});
    redraw();
    try {
        await commands.add_account(organization_id, address);
    } catch (error) {
        if (question === last_question) {
            stop_connecting({type: "failed", problem: get_problem_from_error(error)});
        }
    }
}

function stop_connecting(new_status: Status): void {
    set_status(new_status);
    redraw();
    focus_address();
}

export function focus_address(): void {
    document.querySelector<HTMLElement>("#organization-url")?.focus();
}

function get_problem_from_error(error: unknown): Problem {
    if (!errors.is_command_error(error)) {
        console.error(error);
        return {text: $t({defaultMessage: "Something went wrong. Try again."})};
    }
    if (typeof error !== "string") {
        if ("not_found" in error) {
            return {
                text: $t(
                    {
                        defaultMessage:
                            "No Zulip organization found at {address}. Check the address and try again.",
                    },
                    {address: organization_ui.get_display_url(error.not_found)},
                ),
            };
        }
        if ("server_error" in error) {
            return {
                text: $t(
                    {
                        defaultMessage:
                            "{address} has a problem right now. Try again in a few minutes.",
                    },
                    {address: organization_ui.get_display_url(error.server_error)},
                ),
            };
        }
        if ("unreachable" in error) {
            return {
                text: $t(
                    {
                        defaultMessage:
                            "Can't reach {address}. Check the address and your internet connection, and try again.",
                    },
                    {address: organization_ui.get_display_url(error.unreachable)},
                ),
            };
        }
        if ("invalid_certificate" in error) {
            return {
                text: $t(
                    {
                        defaultMessage:
                            "The certificate for {address} isn't valid, so Zulip didn't connect.",
                    },
                    {address: organization_ui.get_display_url(error.invalid_certificate)},
                ),
            };
        }
        if ("not_saved" in error) {
            return {text: errors.describe_save_failure(error.not_saved)};
        }
        if ("already_added" in error) {
            // If that organization is gone meanwhile, the user can add it now.
            return {
                text: $t({defaultMessage: "Something went wrong. Try again."}),
                organization_id: error.already_added,
            };
        }
    }
    if (error === "unusable_enterprise_config") {
        return {text: errors.get_unusable_enterprise_config_text()};
    }
    if (error === "no_certificates") {
        return {
            text: $t({
                defaultMessage:
                    "This computer has no certificates, so Zulip didn't connect. Install the package ca-certificates, and then restart Zulip.",
            }),
        };
    }
    if (error === "proxy_unsupported") {
        return {
            text: is_proxy_locked
                ? $t({
                      defaultMessage:
                          "Zulip can't use the proxy that your administrator chose, so it didn't connect.",
                  })
                : $t({
                      defaultMessage:
                          "Zulip can't use your proxy settings, so it didn't connect. Change them in the network settings.",
                  }),
        };
    }
    if (looks_like_email(address)) {
        const text = $t_html(
            {
                defaultMessage:
                    "This looks like an email address. Enter the address of your organization, or <z-accounts-link>find your accounts by email</z-accounts-link>.",
            },
            {"z-accounts-link": (content) => render_external_link(get_accounts_url(), content)},
        );
        return {text: html`${text}`};
    }
    return {text: $t({defaultMessage: "Enter an address such as your-org.zulipchat.com."})};
}

function looks_like_email(input: string): boolean {
    return /^[^\s/:@]+@[^\s/:@]+$/.test(input.trim());
}
