export interface UploadTransportResult {
  status: number;
  ok: boolean;
  jobId?: string | undefined;
  error?: string | undefined;
}

function parseJsonBody(text: string): {
  jobId?: string | undefined;
  error?: string | undefined;
} {
  if (!text) return {};
  try {
    const parsed = JSON.parse(text) as {
      jobId?: string;
      job_id?: string;
      message?: string;
      error?: string;
    };
    return {
      jobId: parsed.jobId ?? parsed.job_id,
      error: parsed.message ?? parsed.error,
    };
  } catch {
    return { error: text };
  }
}

async function readErrorBody(res: Response): Promise<string> {
  try {
    if (typeof res.text === 'function') {
      const text = await res.text();
      return parseJsonBody(text).error ?? '';
    }
  } catch {
    // Ignore body read errors
  }
  return '';
}

function uploadViaXhr(
  url: string,
  headers: Record<string, string>,
  formData: FormData,
): Promise<UploadTransportResult> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open('POST', url);
    for (const [key, value] of Object.entries(headers)) {
      xhr.setRequestHeader(key, value);
    }
    xhr.onload = () => {
      const { jobId, error } = parseJsonBody(xhr.responseText || '');
      resolve({
        status: xhr.status,
        ok: xhr.status >= 200 && xhr.status < 300,
        jobId,
        error,
      });
    };
    xhr.onerror = () => reject(new Error('Upload network error'));
    xhr.ontimeout = () => reject(new Error('Upload request timed out'));
    xhr.send(formData);
  });
}

function isReactNativeRuntime(): boolean {
  return (
    typeof navigator !== 'undefined' &&
    navigator.product === 'ReactNative' &&
    typeof XMLHttpRequest !== 'undefined'
  );
}

export async function postMultipartUpload(
  url: string,
  headers: Record<string, string>,
  formData: FormData,
): Promise<UploadTransportResult> {
  if (isReactNativeRuntime()) {
    return uploadViaXhr(url, headers, formData);
  }

  const res = await fetch(url, {
    method: 'POST',
    headers,
    body: formData,
  });

  let jobId: string | undefined;
  if (res.status === 202 && typeof res.json === 'function') {
    const body = (await res.json().catch(() => null)) as { jobId?: string; job_id?: string } | null;
    jobId = body?.jobId ?? body?.job_id;
  }

  const ok = res.status >= 200 && res.status < 300;
  const error = ok ? undefined : await readErrorBody(res);
  return { status: res.status, ok, jobId, error };
}
