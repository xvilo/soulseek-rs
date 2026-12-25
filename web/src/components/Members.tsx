import type { RoomMember, UserStatus } from "../api/types";
import { groupMembers } from "../people";
import { UserName } from "./UserCard";

const TONES: Record<UserStatus, string> = { Online: "success", Away: "warning", Offline: "muted" };

export function Members({ members }: { members: RoomMember[] }) {
  return (
    <div className="members">
      {groupMembers(members).map(({ status, usernames }) => (
        <section key={status}>
          <h3>
            {status} <span className="count">{usernames.length.toLocaleString("en-US")}</span>
          </h3>
          <ul className={status === "Online" ? undefined : "dimmed"}>
            {usernames.map((username) => (
              <li key={username}>
                <UserName className="member" username={username} title={username}>
                  <span className={`dot ${TONES[status]}`} />
                  <span className="name">{username}</span>
                </UserName>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}
