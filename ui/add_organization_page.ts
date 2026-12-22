// The page to add an organization. It is also the first page of a new user.

import {type TemplateResult, html, nothing} from "lit-html";
import {ifDefined} from "lit-html/directives/if-defined.js";
import {live} from "lit-html/directives/live.js";

import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";

import {run} from "./actions.ts";
import * as commands from "./commands.ts";
import {$t, $t_html} from "./i18n.ts";
import {icon} from "./icons.ts";
import {redraw} from "./redraw.ts";

const ACCOUNTS_URL = "https://zulipchat.com/accounts/find";
const NEW_ORGANIZATION_URL = "https://zulip.com/new/";

type Status = {type: "typing"} | {type: "connecting"} | {type: "failed"};

let address = "";
let status: Status = {type: "typing"};
// An answer counts only if nothing happened since the question.
let last_question = 0;

export function reset_add_organization_page(): void {
    address = "";
    set_status({type: "typing"});
}

function set_status(new_status: Status): number {
    status = new_status;
    last_question += 1;
    return last_question;
}

export function add_organization_page(organizations: OrganizationSnapshot[]): TemplateResult {
    const is_first = organizations.length === 0;
    const is_connecting = status.type === "connecting";
    const has_failed = status.type === "failed";
    return html`<main tabindex="-1" class="page">
        ${is_first ? nothing : page_header()}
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
            <form novalidate @submit=${submit}>
                <label for="organization-url">${$t({defaultMessage: "Organization URL"})}</label
                ><input
                    class="field"
                    id="organization-url"
                    placeholder="your-org.zulipchat.com"
                    autocomplete="off"
                    autocapitalize="off"
                    spellcheck="false"
                    .value=${live(address)}
                    aria-invalid=${ifDefined(has_failed ? "true" : undefined)}
                    aria-describedby="organization-url-description"
                    ?disabled=${is_connecting}
                    @input=${on_input}
                />
                <div id="organization-url-description">${description()}</div>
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
            ${links()}
        </div>
    </main>`;
}

export function close_add_organization_page(): void {
    // This also stops an attempt to connect.
    reset_add_organization_page();
    run(commands.show_view("organization"));
}

function page_header(): TemplateResult {
    return html`<header class="page-header">
        <button
            type="button"
            class="header-back"
            title=${$t({defaultMessage: "Back (Esc)"})}
            aria-label=${$t({defaultMessage: "Back to your organization"})}
            @click=${close_add_organization_page}
        >
            ${icon("arrow-left")}</button
        ><b>${$t({defaultMessage: "Add organization"})}</b>
    </header>`;
}

function description(): TemplateResult {
    if (status.type === "failed") {
        return html`<p class="field-error" role="alert">
            ${icon("exclamation-circle")}<span
                >${$t({defaultMessage: "Something went wrong. Try again."})}</span
            >
        </p>`;
    }
    return html`<p class="hint soft">
        ${$t({
            defaultMessage: "A Zulip Cloud organization needs only its name, such as fernwood.",
        })}
    </p>`;
}

function links(): TemplateResult {
    return html`<p class="links soft">
        ${$t_html(
            {
                defaultMessage:
                    "<accounts>Find your accounts by email</accounts> or <new>create an organization</new>",
            },
            {
                accounts: (content) => external_link(ACCOUNTS_URL, content),
                new: (content) => external_link(NEW_ORGANIZATION_URL, content),
            },
        )}
    </p>`;
}

function external_link(url: string, content: unknown): TemplateResult {
    return html`<a class="link" href=${url} target="_blank" rel="noreferrer">${content}</a>`;
}

function on_input({currentTarget: input}: Event): void {
    if (!(input instanceof HTMLInputElement)) {
        return;
    }
    address = input.value;
    set_status({type: "typing"});
    redraw();
}

async function submit(event: Event): Promise<void> {
    event.preventDefault();
    if (status.type === "connecting") {
        return;
    }
    const question = set_status({type: "connecting"});
    redraw();
    try {
        const info = await commands.find_organization(address);
        // The user can stop until here.
        if (question === last_question) {
            await commands.add_organization(info);
        }
    } catch (error) {
        if (question === last_question) {
            console.error(error);
            stop_connecting({type: "failed"});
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
