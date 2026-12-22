import {type TemplateResult, html} from "lit-html";

// The icons of design/icons.css.
export type IconName = "chevron-down" | "exclamation-circle" | "log-in";

export function icon(name: IconName): TemplateResult {
    return html`<i class="zi zi-${name}" aria-hidden="true"></i>`;
}
