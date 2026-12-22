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
            "proxy_unsupported",
            "unknown_organization",
            "managed",
            "invalid_setting",
        ].includes(error);
    }
    return (
        typeof error === "object" &&
        error !== null &&
        ("already_added" in error ||
            "invalid_certificate" in error ||
            "not_found" in error ||
            "not_saved" in error)
    );
}

export function save_error_text(error: SaveError): string {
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
