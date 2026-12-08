export interface ParsedGs1Barcode {
  gtin: string | null;
  expiryDate: string | null;
  batchNumber: string | null;
  serialNumber: string | null;
}

/**
 * Parses GS1-128 / GS1 DataMatrix healthcare barcodes using standard Application Identifiers:
 * - `(01)` 14-digit GTIN
 * - `(17)` Expiry date `YYMMDD` -> normalized `YYYY-MM-DD`
 * - `(10)` Batch / Lot number
 * - `(21)` Serial number
 */
export function parseGs1Barcode(raw: string): ParsedGs1Barcode | null {
  const cleaned = raw.trim();
  if (!cleaned) {
    return null;
  }

  let gtin: string | null = null;
  let expiryDate: string | null = null;
  let batchNumber: string | null = null;
  let serialNumber: string | null = null;

  const pattern = /\((\d{2})\)([^(]+)/g;
  let match: RegExpExecArray | null = pattern.exec(cleaned);
  while (match !== null) {
    const ai = match[1];
    const value = (match[2] ?? '').trim();

    if (ai === '01' && /^\d{14}$/.test(value)) {
      gtin = value;
    } else if (ai === '17' && /^\d{6}$/.test(value)) {
      const yy = value.slice(0, 2);
      const mm = value.slice(2, 4);
      const dd = value.slice(4, 6) === '00' ? '28' : value.slice(4, 6);
      expiryDate = `20${yy}-${mm}-${dd}`;
    } else if (ai === '10' && value.length > 0) {
      batchNumber = value;
    } else if (ai === '21' && value.length > 0) {
      serialNumber = value;
    }

    match = pattern.exec(cleaned);
  }

  if (!gtin && !batchNumber && !expiryDate && !serialNumber) {
    return null;
  }

  return { gtin, expiryDate, batchNumber, serialNumber };
}
