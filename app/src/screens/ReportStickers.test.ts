// "Report a problem" stickers (D-352 to D-357): the sticker screen's
// second mode, its plain warning, private things counted but never named,
// and a report that says which thing it is about.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, cleanup, waitFor } from '@testing-library/svelte';
import { useBackend } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';
import { app } from '../lib/state.svelte';
import Labels from './Labels.svelte';
import Reports from './Reports.svelte';

const layout = {
  page_width: 215.9,
  page_height: 279.4,
  columns: 4,
  rows: 6,
  label_width: 38.1,
  label_height: 38.1,
  margin_left: 10,
  margin_top: 10,
  gap_x: 8,
  gap_y: 6,
  outline: false,
};
const presets = [{ key: 'letter-30', label: 'Letter', layout }];
const link = {
  id: 'l1',
  kind: 'report',
  label: 'Stickers at 12 Oak Street',
  property_id: 'p1',
  property_name: '12 Oak Street',
  unit_name: null,
  active: true,
  needs_remaking: false,
  until_move_out: false,
  stickers: true,
  expires: '2027-11-30T00:00:00Z',
  url: 'https://sync.example.net/l/#x',
};
const sticker = (id: string, name: string, on_link: boolean) => ({
  item_id: id,
  name,
  room_name: 'Basement',
  code: 'Report a problem',
  url: `https://sync.example.net/l/#x.${id}`,
  qr_svg: '<svg></svg>',
  on_link,
});

describe('report a problem stickers', () => {
  beforeEach(() => {
    cleanup();
    app.status = { property: { id: 'p1' }, properties: [{ id: 'p1', name: '12 Oak Street', time_zone: 'America/New_York' }] } as never;
  });

  it('warns plainly, counts private things without naming them, and gets things ready before printing', async () => {
    const fake = new FakeBackend({
      label_sheet: () => ({ presets, stickers: [{ ...sticker('a', 'Water heater', false), code: 'HW-AAAAA', url: 'housewright://item/a' }] }),
      share_links: () => [link, { ...link, id: 'j1', kind: 'job', label: 'Rivera Plumbing' }],
      report_stickers: () => ({
        link,
        presets,
        stickers: [sticker('a', 'Water heater', true), sticker('b', 'Furnace', false)],
        private_left_out: 1,
      }),
      prepare_report_stickers: () => ({
        link,
        presets,
        stickers: [sticker('a', 'Water heater', true), sticker('b', 'Furnace', true)],
        private_left_out: 1,
      }),
      label_sheet_pdf: () => null,
    });
    useBackend(fake);
    render(Labels);
    await screen.findByTestId('sticker-preview');
    await fireEvent.click(screen.getByTestId('mode-report'));
    expect((await screen.findByTestId('sticker-warning')).textContent).toMatch(/Anyone who can see one of these stickers can use it/);
    const preview = await screen.findByTestId('report-sticker-preview');
    expect(preview.textContent).toContain('Water heater');
    expect(screen.getByTestId('private-left-out').textContent).toMatch(/1 thing is marked private/);
    expect(screen.getByTestId('sticker-lifetime').textContent).toMatch(/Extend the link/);
    // Only report links are offered.
    const select = screen.getByLabelText('Which report link?') as HTMLSelectElement;
    expect(Array.from(select.options).map((o) => o.textContent)).toEqual([
      'Stickers at 12 Oak Street',
      'A new link just for these stickers',
    ]);
    expect(screen.queryByTestId('shared-link-warning')).toBeNull();
    // The furnace is not on the link yet: choose it, then print.
    const boxes = preview.querySelectorAll('input[type=checkbox]');
    await fireEvent.click(boxes[1]);
    await fireEvent.click(screen.getByTestId('make-report-sheet-pdf'));
    await waitFor(() => expect(fake.calls.some((c) => c.cmd === 'label_sheet_pdf')).toBe(true));
    const prep = fake.calls.find((c) => c.cmd === 'prepare_report_stickers');
    expect(prep?.args).toEqual({ link_id: 'l1', item_ids: ['b'] });
    const pdf = fake.calls.find((c) => c.cmd === 'label_sheet_pdf');
    expect(pdf?.args).toMatchObject({ link_id: 'l1', item_ids: ['a', 'b'] });
  });

  it("warns before using a tenant's own link, and prefers a new one (M2)", async () => {
    const tenants = { ...link, id: 't1', label: 'Tenants at 12 Oak Street', stickers: false, until_move_out: true };
    const fake = new FakeBackend({
      label_sheet: () => ({ presets, stickers: [{ ...sticker('a', 'Water heater', false), code: 'HW-AAAAA' }] }),
      share_links: () => [tenants],
      report_stickers: () => ({ link: tenants, presets, stickers: [sticker('a', 'Water heater', false)], private_left_out: 0 }),
      prepare_report_stickers: () => ({ link: tenants, presets, stickers: [sticker('a', 'Water heater', true)], private_left_out: 0 }),
      label_sheet_pdf: () => null,
    });
    useBackend(fake);
    render(Labels);
    await screen.findByTestId('sticker-preview');
    await fireEvent.click(screen.getByTestId('mode-report'));
    // Default: a new link just for stickers, not the tenant's.
    expect(await screen.findByTestId('make-sticker-link')).toBeTruthy();
    const select = screen.getByLabelText('Which report link?') as HTMLSelectElement;
    expect(select.value).toBe('');
    await fireEvent.change(select, { target: { value: 't1' } });
    const warn = await screen.findByTestId('shared-link-warning');
    expect(warn.textContent).toMatch(/not made for stickers and stops by itself at move-out/);
    const preview = await screen.findByTestId('report-sticker-preview');
    await fireEvent.click(preview.querySelectorAll('input[type=checkbox]')[0]);
    const make = screen.getByTestId('make-report-sheet-pdf') as HTMLButtonElement;
    // The water heater was just ticked and is not on the link yet, so
    // printing would add it: that needs the confirmation.
    expect(make.disabled).toBe(true);
    await fireEvent.click(screen.getByTestId('confirm-shared'));
    expect(make.disabled).toBe(false);
    await fireEvent.click(make);
    await waitFor(() => expect(fake.calls.some((c) => c.cmd === 'prepare_report_stickers')).toBe(true));
    expect(fake.calls.find((c) => c.cmd === 'prepare_report_stickers')?.args).toEqual({
      link_id: 't1',
      item_ids: ['a'],
      confirm_shared: true,
    });
  });

  it("prints things already on a tenant's link without asking again", async () => {
    const tenants = { ...link, id: 't1', label: 'Tenants at 12 Oak Street', stickers: false };
    useBackend(
      new FakeBackend({
        label_sheet: () => ({ presets, stickers: [{ ...sticker('a', 'Water heater', false), code: 'HW-AAAAA' }] }),
        share_links: () => [tenants],
        report_stickers: () => ({ link: tenants, presets, stickers: [sticker('a', 'Water heater', true)], private_left_out: 0 }),
      }),
    );
    render(Labels);
    await screen.findByTestId('sticker-preview');
    await fireEvent.click(screen.getByTestId('mode-report'));
    const select = (await screen.findByLabelText('Which report link?')) as HTMLSelectElement;
    await fireEvent.change(select, { target: { value: 't1' } });
    await screen.findByTestId('report-sticker-preview');
    expect((screen.getByTestId('make-report-sheet-pdf') as HTMLButtonElement).disabled).toBe(false);
  });

    it('takes a thing off the link (M4)', async () => {
    const fake = new FakeBackend({
      label_sheet: () => ({ presets, stickers: [{ ...sticker('a', 'Water heater', false), code: 'HW-AAAAA' }] }),
      share_links: () => [link],
      report_stickers: () => ({ link, presets, stickers: [sticker('a', 'Water heater', true)], private_left_out: 0 }),
      remove_report_stickers: () => ({ link, presets, stickers: [sticker('a', 'Water heater', false)], private_left_out: 0 }),
    });
    useBackend(fake);
    window.confirm = () => true;
    render(Labels);
    await screen.findByTestId('sticker-preview');
    await fireEvent.click(screen.getByTestId('mode-report'));
    await fireEvent.click(await screen.findByTestId('remove-sticker'));
    await waitFor(() => expect(screen.queryByTestId('remove-sticker')).toBeNull());
    expect(fake.calls.find((c) => c.cmd === 'remove_report_stickers')?.args).toEqual({ link_id: 'l1', item_ids: ['a'] });
  });

  it('shows report mode even when the household stickers cannot load (N4)', async () => {
    useBackend(
      new FakeBackend({
        label_sheet: () => {
          throw new Error('boom');
        },
        share_links: () => [link],
        report_stickers: () => ({ link, presets, stickers: [sticker('a', 'Water heater', true)], private_left_out: 0 }),
      }),
    );
    render(Labels);
    await fireEvent.click(await screen.findByTestId('mode-report'));
    expect(await screen.findByTestId('report-sticker-preview')).toBeTruthy();
  });

  it('offers to make a link just for stickers when there is none', async () => {
    useBackend(
      new FakeBackend({
        label_sheet: () => ({ presets, stickers: [{ ...sticker('a', 'Water heater', false), code: 'HW-AAAAA' }] }),
        share_links: () => [],
      }),
    );
    render(Labels);
    await screen.findByTestId('sticker-preview');
    await fireEvent.click(screen.getByTestId('mode-report'));
    expect(await screen.findByTestId('make-sticker-link')).toBeTruthy();
    expect(screen.queryByTestId('report-sticker-preview')).toBeNull();
  });

  it('names the thing a report from a sticker is about', async () => {
    useBackend(
      new FakeBackend({
        reports: () => [
          {
            id: 'r1',
            kind: 'report',
            link_label: 'Stickers',
            property_name: '12 Oak Street',
            unit_id: null,
            unit_name: null,
            received_at: '2026-11-30T12:00:00Z',
            area: 'Basement',
            urgency: 'soon',
            text: 'It is leaking',
            photos: 0,
            done: false,
            status: 'new',
            status_label: 'New',
            task_id: null,
            item_id: 'a',
            item_name: 'Water heater',
          },
        ],
        links_status: () => ({ last_error: null, refused: 0 }),
      }),
    );
    render(Reports);
    const list = await screen.findByTestId('reports');
    await waitFor(() => expect(list.textContent).toContain('Water heater: It is leaking'));
  });
});
