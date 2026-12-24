// The errors of the app's commands, which arrive as unknown values.

import type {FindOrganizationError} from "../generated/FindOrganizationError.ts";
import type {SaveError} from "../generated/SaveError.ts";
import type {StateError} from "../generated/StateError.ts";

import {$t} from "./i18n.ts";

type CommandError = FindOrganizationError | StateError;

// A command can only reject with these, or with a message from Tauri itself.
export function is_command_error(error: unknown): error is CommandError {
    if (typeof error === "string") {
        return [
            "invalid_address",
            "no_certificates",
            "proxy_unsupported",
            "unusable_enterprise_config",
            "unknown_organization",
            "managed",
        ].includes(error);
    }
    return (
        typeof error === "object" &&
        error !== null &&
        ("already_added" in error ||
            "invalid_certificate" in error ||
            "invalid_setting" in error ||
            "not_found" in error ||
            "not_saved" in error ||
            "server_error" in error ||
            "unreachable" in error)
    );
}

export function describe_save_failure(error: SaveError): string {
    return error === "failed"
        ? $t({
              defaultMessage:
                  "Zulip couldn't save your last change. Check that your disk isn't full, then try again.",
          })
        : $t(
              {
                  defaultMessage:
                      "Zulip couldn't save your last change, because it isn't allowed to write to {folder}.",
              },
              {folder: error.not_allowed},
          );
}

export function get_unusable_enterprise_config_text(): string {
    return $t({
        defaultMessage:
            "The file global_config.json is damaged, so Zulip didn't connect. Ask your administrator to repair it, and then restart Zulip.",
    });
}
