import { describe, it, expect, vi } from 'vitest';
import { render, fireEvent } from '@testing-library/react';
import { CasUploadModal } from './CasUploadModal';

describe('CasUploadModal', () => {
  it('closes on Escape key and backdrop click when not uploading', () => {
    const onClose = vi.fn();
    const { container } = render(
      <CasUploadModal
        isOpen
        uploading={false}
        uploadStatusMsg=""
        password=""
        onPasswordChange={vi.fn()}
        onFileUpload={vi.fn()}
        onClose={onClose}
      />
    );

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);

    const overlay = container.querySelector('.modal-overlay');
    expect(overlay).not.toBeNull();
    if (overlay) {
      fireEvent.click(overlay);
    }
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it('does not close on Escape or backdrop click when upload is in progress', () => {
    const onClose = vi.fn();
    const { container } = render(
      <CasUploadModal
        isOpen
        uploading
        uploadStatusMsg="Uploading..."
        password=""
        onPasswordChange={vi.fn()}
        onFileUpload={vi.fn()}
        onClose={onClose}
      />
    );

    fireEvent.keyDown(window, { key: 'Escape' });
    const overlay = container.querySelector('.modal-overlay');
    if (overlay) {
      fireEvent.click(overlay);
    }
    expect(onClose).not.toHaveBeenCalled();
  });

  it('does not close when clicking inside the modal dialog', () => {
    const onClose = vi.fn();
    const { container } = render(
      <CasUploadModal
        isOpen
        uploading={false}
        uploadStatusMsg=""
        password=""
        onPasswordChange={vi.fn()}
        onFileUpload={vi.fn()}
        onClose={onClose}
      />
    );

    const modal = container.querySelector('.modal');
    expect(modal).not.toBeNull();
    if (modal) {
      fireEvent.click(modal);
    }
    expect(onClose).not.toHaveBeenCalled();
  });
});
