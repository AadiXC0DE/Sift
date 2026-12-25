import { Suspense, type ComponentProps } from 'react';
import { lazyNow } from '../../lib/lazyNow';
import { KeepTyping } from '../../lib/typeAhead';

const Picker = lazyNow(() => import('./LabelPicker').then((m) => m.LabelPicker));

/** The label picker, loaded after the inbox is there. */
export function LabelPicker(props: ComponentProps<typeof Picker>) {
  return (
    <Suspense fallback={<KeepTyping />}>
      <Picker {...props} />
    </Suspense>
  );
}
LabelPicker.preload = Picker.preload;
