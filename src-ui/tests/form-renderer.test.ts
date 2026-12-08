import { beforeEach, describe, expect, it, vi } from 'vitest';
import { FormRenderer } from '@shell/form-renderer';
import { getBundledFormById } from '@shell/config-data';

describe('Universal JSON Schema FormRenderer', () => {
  let container: HTMLElement;

  beforeEach(() => {
    container = document.createElement('div');
    document.body.replaceChildren(container);
  });

  it('renders vitals form, calculates BMI deterministically, and triggers clinical fever alert', () => {
    const schema = getBundledFormById('zh-form-vitals-capture');
    expect(schema).toBeDefined();

    const onSubmit = vi.fn();
    const renderer = new FormRenderer(container, {
      schema: schema!,
      locale: 'en',
      onSubmit,
    });

    const weightInput = container.querySelector<HTMLInputElement>('[name="weight_kg"]')!;
    const heightInput = container.querySelector<HTMLInputElement>('[name="height_cm"]')!;
    const tempInput = container.querySelector<HTMLInputElement>('[name="body_temperature_c"]')!;
    const bmiInput = container.querySelector<HTMLInputElement>('[name="bmi_calculated"]')!;

    expect(weightInput).toBeTruthy();
    expect(heightInput).toBeTruthy();
    expect(tempInput).toBeTruthy();
    expect(bmiInput).toBeTruthy();

    weightInput.value = '68';
    weightInput.dispatchEvent(new Event('input', { bubbles: true }));
    heightInput.value = '170';
    heightInput.dispatchEvent(new Event('input', { bubbles: true }));

    // 68 / ((170/100)^2) = 23.5
    expect(Number(bmiInput.value)).toBeCloseTo(23.5, 1);

    tempInput.value = '39.4';
    tempInput.dispatchEvent(new Event('input', { bubbles: true }));

    const visibleAlerts = Array.from(
      container.querySelectorAll<HTMLElement>('.zh-field-alert, .zh-alert'),
    ).filter((a) => !a.hidden && (a.textContent ?? '').trim().length > 0);
    expect(visibleAlerts.length).toBeGreaterThanOrEqual(1);

    renderer.destroy();
  });

  it('renders bilingual Bangla (bn) labels and accurate WHO ICD-11 terminology badges', () => {
    const schema = getBundledFormById('zh-form-clinical-triage');
    expect(schema).toBeDefined();

    const renderer = new FormRenderer(container, {
      schema: schema!,
      locale: 'bn',
      onSubmit: vi.fn(),
    });

    const heading = container.querySelector('.zh-section-title');
    expect(heading?.textContent).toBeTruthy();
    expect(heading?.textContent).toMatch(/ট্রায়াজ/);

    // Verify WHO ICD-11 terminology badge renders accurately
    const badges = Array.from(container.querySelectorAll('.zh-terminology-code')).map(
      (b) => b.textContent ?? '',
    );
    expect(badges.some((t) => t.includes('ICD-11'))).toBe(true);

    renderer.destroy();
  });

  it('progressively cascades CPI Bangladesh Admin 0-5 -> Camp -> Block -> Sub-Block with Camp=Site badge', () => {
    const schema = getBundledFormById('zh-form-household-assessment');
    expect(schema).toBeDefined();

    const renderer = new FormRenderer(container, {
      schema: schema!,
      locale: 'en',
      onSubmit: vi.fn(),
    });

    const geoRoot = container.querySelector('.zh-geo-cascade');
    expect(geoRoot).toBeTruthy();

    const pickLevel = (levelLabel: string, uuid: string) => {
      const sel = geoRoot!.querySelector<HTMLSelectElement>(`select[aria-label="${levelLabel}"]`);
      expect(sel, `expected progressive select for ${levelLabel}`).toBeTruthy();
      sel!.value = uuid;
      sel!.dispatchEvent(new Event('change', { bubbles: true }));
    };

    pickLevel('ADMIN_0', 'geo-bd-admin0-001');
    pickLevel('ADMIN_1', 'geo-bd-admin1-ctg');
    pickLevel('ADMIN_2', 'geo-bd-admin2-cxb');
    pickLevel('ADMIN_3', 'geo-bd-admin3-ukh');
    pickLevel('ADMIN_4', 'geo-bd-admin4-rajapalong');
    pickLevel('ADMIN_5', 'geo-bd-admin5-raja-w2');
    pickLevel('CAMP', 'geo-bd-camp-04');

    const siteBadge = geoRoot!.querySelector<HTMLElement>('.zh-geo-badge');
    expect(siteBadge).toBeTruthy();
    expect(siteBadge?.hidden).toBe(false);
    expect(siteBadge?.textContent).toContain('ZH-BD-SITE-000104');

    // Selecting Camp 4 also unlocks Block -> Sub-Block cascade
    pickLevel('BLOCK', 'geo-bd-c4-blk-a');
    const subBlockSelect = geoRoot!.querySelector<HTMLSelectElement>('select[aria-label="SUB_BLOCK"]');
    expect(subBlockSelect).toBeTruthy();

    renderer.destroy();
  });

  it('parses GS1 DataMatrix (01)(17)(10)(21) in stock intake form and auto-fills GTIN, expiry, and batch', () => {
    const schema = getBundledFormById('zh-form-erp-gs1-stock-intake-grn');
    expect(schema).toBeDefined();

    const renderer = new FormRenderer(container, {
      schema: schema!,
      locale: 'en',
      onSubmit: vi.fn(),
    });

    const gs1Input = container.querySelector<HTMLInputElement>('[name="gs1_datamatrix_raw"]')!;
    const batchInput = container.querySelector<HTMLInputElement>('[name="batch_number"]')!;
    const expiryInput = container.querySelector<HTMLInputElement>('[name="expiry_date"]')!;
    const gtinInput = container.querySelector<HTMLInputElement>('[name="gtin_14"]')!;

    expect(gs1Input).toBeTruthy();
    gs1Input.value = '(01)08901234560012(17)271231(10)AMX-2026-09(21)SN9981';
    gs1Input.dispatchEvent(new Event('input', { bubbles: true }));

    expect(gtinInput.value).toBe('08901234560012');
    expect(batchInput.value).toBe('AMX-2026-09');
    expect(expiryInput.value).toBe('2027-12-31');

    renderer.destroy();
  });
});
