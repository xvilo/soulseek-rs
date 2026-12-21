import type { AnchorHTMLAttributes, MouseEvent } from "react";
import { formatRoute, navigate, type Route } from "../router";

type Props = Omit<AnchorHTMLAttributes<HTMLAnchorElement>, "href"> & { to: Route; replace?: boolean };

/** A real link, so it can be copied or opened in a new tab; a plain click
 * stays in the page. */
export function Link({ to, replace, onClick, ...rest }: Props) {
  const follow = (event: MouseEvent<HTMLAnchorElement>) => {
    onClick?.(event);
    if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    if (rest.target && rest.target !== "_self") return;
    event.preventDefault();
    navigate(to, { replace });
  };
  return <a {...rest} href={formatRoute(to)} onClick={follow} />;
}
