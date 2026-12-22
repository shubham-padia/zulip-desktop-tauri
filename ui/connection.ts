// What to say about the connection of an organization.

import type {Connection} from "../generated/Connection.ts";
import type {ConnectionProblem} from "../generated/ConnectionProblem.ts";

import {$t} from "./i18n.ts";

// `description` follows the name of an organization, and `title` stands alone.
export type ConnectionMark = {description: string; title: string};

// The mark beside an organization, or null if there is nothing to say.
export function connection_mark(connection: Connection): ConnectionMark | null {
    if (connection.type === "failed") {
        return problem_mark(connection.problem);
    }
    if (connection.type === "logged_out") {
        return {
            description: $t({defaultMessage: "logged out"}),
            title: $t({defaultMessage: "Logged out"}),
        };
    }
    return null;
}

function problem_mark(problem: ConnectionProblem): ConnectionMark {
    switch (problem) {
        case "unreachable":
            return {
                description: $t({defaultMessage: "can't connect"}),
                title: $t({defaultMessage: "Can't connect"}),
            };
        case "server_error":
            return {
                description: $t({defaultMessage: "server error"}),
                title: $t({defaultMessage: "Server error"}),
            };
        default:
            return {
                description: $t({defaultMessage: "certificate problem"}),
                title: $t({defaultMessage: "Certificate problem"}),
            };
    }
}
