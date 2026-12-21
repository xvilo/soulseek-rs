import type { CSSProperties } from "react";
import { Link } from "./Link";

export function UserActions({ username }: { username: string }) {
  return (
    <span className="row-actions">
      <Link className="link" to={{ page: "browse", user: username, folder: null }}>
        Browse
      </Link>
      <Link className="link" to={{ page: "chat", user: username }}>
        Message
      </Link>
    </span>
  );
}

/** A username that opens the user's page. */
export function UserLink({ username, className, style }: { username: string; className?: string; style?: CSSProperties }) {
  return (
    <Link className={`user-link${className ? ` ${className}` : ""}`} style={style} to={{ page: "users", user: username }}>
      {username}
    </Link>
  );
}
