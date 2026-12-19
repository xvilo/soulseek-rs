import type { RemoteFile } from "../api/types";
import { qualityChip, qualityTier } from "../format";

/** Lossless stands out in the accent, good lossy files in the text colour,
 * the rest recede. The label says the format, so it never relies on colour. */
export function QualityChip({ file }: { file: RemoteFile }) {
  const label = qualityChip(file);
  if (!label) return null;
  return <span className={`chip ${qualityTier(file)}`}>{label}</span>;
}
