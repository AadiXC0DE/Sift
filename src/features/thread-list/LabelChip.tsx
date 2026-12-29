import { Chip } from '../../ui/Chip';
import { labelColor, labelInk } from '../../lib/labelColor';
import { labelKey, useLabels } from '../../stores/labelsStore';
import { useSettings } from '../../stores/settingsStore';

/** A label on a conversation, under its own name and in its own color. */
export function LabelChip({ accountId, id, leaf }: { accountId: string; id: string; leaf?: boolean }) {
  const look = useLabels((s) => s.looks[labelKey(accountId, id)]);
  const chosen = useSettings((s) => s.settings.labelColors);
  return (
    <Chip
      label={look?.name ?? id}
      color={look && labelInk(labelColor(look, chosen))}
      // As much as src/lib/labelColor.test.ts measures.
      tint={look ? 12 : undefined}
      leaf={leaf}
    />
  );
}
