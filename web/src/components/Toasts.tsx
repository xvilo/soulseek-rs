import { useEffect, useState } from "react";
import type { Notification } from "../api/socket";
import { useSocket } from "../store";

const TOAST_MS = 6000;

export function Toasts() {
  const socket = useSocket();
  const [toasts, setToasts] = useState<Notification[]>([]);

  useEffect(
    () =>
      socket.onNotice((notification) => {
        setToasts((current) => [...current.slice(-4), notification]);
        setTimeout(() => setToasts((current) => current.filter((t) => t.id !== notification.id)), TOAST_MS);
      }),
    [socket],
  );

  return (
    <div className="toasts" role="status">
      {toasts.map((toast) => (
        <div key={toast.id} className={`toast ${toast.level.toLowerCase()}`}>
          {toast.text}
        </div>
      ))}
    </div>
  );
}
