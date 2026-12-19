import { useUserActions } from "../store";

export function UserActions({ username }: { username: string }) {
  const actions = useUserActions();
  return (
    <span className="row-actions">
      <button className="link" onClick={() => actions.browse(username)}>
        Browse
      </button>
      <button className="link" onClick={() => actions.message(username)}>
        Message
      </button>
    </span>
  );
}
