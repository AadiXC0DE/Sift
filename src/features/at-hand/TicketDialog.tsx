import { useMemo } from 'react';
import { azteccode, drawingSVG, pdf417, qrcode } from 'bwip-js/generic';
import { Dialog } from '../../ui/Dialog';
import type { Barcode } from './ipc';

const DRAW = { qr: qrcode, aztec: azteccode, pdf417 };

/** The code of a ticket as a picture, or nothing when it can't be drawn. */
function draw({ format, message }: Barcode): string | null {
  // What a pass holds is Latin-1, and scanners expect just these bytes.
  const binary = /[^\x00-\x7f]/.test(message) && !/[^\x00-\xff]/.test(message);
  try {
    return DRAW[format]({ bcid: format, text: message, scale: 3, binarytext: binary }, drawingSVG());
  } catch {
    return null;
  }
}

/** The code of a ticket, as large as a scanner likes it. */
export function TicketDialog({
  barcode,
  name,
  onClose,
}: {
  barcode: Barcode;
  name: string;
  onClose: () => void;
}) {
  const svg = useMemo(() => draw(barcode), [barcode]);
  return (
    <Dialog open onClose={onClose} title={name} width={480}>
      {svg ? (
        // The library made it from the message alone: it holds one path.
        <div
          className="sift-ticket"
          data-format={barcode.format}
          role="img"
          aria-label="The code of your ticket"
          dangerouslySetInnerHTML={{ __html: svg }}
        />
      ) : (
        <p>This ticket can’t be drawn. Open the attached file on your phone.</p>
      )}
      {svg && <p>If a scanner can’t read it, turn up the brightness of your screen.</p>}
    </Dialog>
  );
}
