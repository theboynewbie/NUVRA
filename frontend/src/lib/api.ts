export function getToken(): string | null {
  return null;
}

export function setToken(_token: string | null) {
  try {
    localStorage.removeItem('nuvra_token');
  } catch {}
}

export async function api<T = any>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers || {});
  if (!(init.body instanceof FormData) && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }
  const res = await fetch(`/api${path}`, { ...init, credentials: 'same-origin', headers });
  const text = await res.text();
  let data: any = {};
  try {
    data = text ? JSON.parse(text) : {};
  } catch {
    data = { raw: text };
  }
  if (!res.ok) {
    throw new Error(data?.error || data?.message || `HTTP ${res.status}`);
  }
  return data as T;
}

export function apiUpload<T = any>(
  path: string,
  formData: FormData,
  onProgress?: (percent: number) => void
): Promise<T> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open('POST', `/api${path}`);
    xhr.withCredentials = true;
    xhr.upload.onprogress = (e) => {
      if (e.lengthComputable && onProgress) {
        onProgress(Math.min(100, Math.round((e.loaded / e.total) * 100)));
      }
    };
    xhr.onload = () => {
      let data: any = {};
      try {
        data = xhr.responseText ? JSON.parse(xhr.responseText) : {};
      } catch {
        data = { raw: xhr.responseText };
      }
      if (xhr.status >= 200 && xhr.status < 300) {
        onProgress?.(100);
        resolve(data as T);
      } else {
        reject(new Error(data?.error || data?.message || `HTTP ${xhr.status}`));
      }
    };
    xhr.onerror = () => reject(new Error('Network error during upload'));
    xhr.send(formData);
  });
}

export interface ChunkUploadProgress {
  percent: number;
  loadedBytes: number;
  totalBytes: number;
  retrying?: number;
}

class ChunkUploadError extends Error {
  status: number;
  retryable: boolean;
  constructor(message: string, status: number, retryable: boolean) {
    super(message);
    this.status = status;
    this.retryable = retryable;
  }
}

function makeUploadId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
    const bytes = new Uint8Array(16);
    crypto.getRandomValues(bytes);
    return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
  }
  return `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 12)}`.padEnd(16, '0');
}

function sleepWithAbort(ms: number, signal?: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) {
      reject(new DOMException('Upload cancelled', 'AbortError'));
      return;
    }
    const timer = setTimeout(() => {
      signal?.removeEventListener('abort', onAbort);
      resolve();
    }, ms);
    const onAbort = () => {
      clearTimeout(timer);
      reject(new DOMException('Upload cancelled', 'AbortError'));
    };
    signal?.addEventListener('abort', onAbort, { once: true });
  });
}

function sendRawChunk(
  url: string,
  blob: Blob,
  onChunkProgress: (loaded: number) => void,
  signal?: AbortSignal
): Promise<any> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) {
      reject(new DOMException('Upload cancelled', 'AbortError'));
      return;
    }
    const xhr = new XMLHttpRequest();
    xhr.open('POST', url);
    xhr.withCredentials = true;
    xhr.timeout = 300_000;
    xhr.setRequestHeader('Content-Type', 'application/octet-stream');

    const cleanup = () => {
      signal?.removeEventListener('abort', onAbort);
    };
    const onAbort = () => {
      cleanup();
      xhr.abort();
      reject(new DOMException('Upload cancelled', 'AbortError'));
    };
    signal?.addEventListener('abort', onAbort, { once: true });

    xhr.upload.onprogress = (e) => {
      if (e.lengthComputable) {
        onChunkProgress(Math.min(blob.size, e.loaded));
      }
    };
    xhr.onload = () => {
      cleanup();
      let data: any = {};
      try {
        data = xhr.responseText ? JSON.parse(xhr.responseText) : {};
      } catch {
        data = { raw: xhr.responseText };
      }
      if (xhr.status >= 200 && xhr.status < 300) {
        onChunkProgress(blob.size);
        resolve(data);
      } else {
        const msg = data?.error || data?.message || `HTTP ${xhr.status}`;
        const retryable = [408, 429, 502, 503, 504].includes(xhr.status);
        reject(new ChunkUploadError(msg, xhr.status, retryable));
      }
    };
    xhr.onerror = () => {
      cleanup();
      reject(new ChunkUploadError('Network error during upload', 0, true));
    };
    xhr.ontimeout = () => {
      cleanup();
      reject(new ChunkUploadError('Upload chunk timed out', 0, true));
    };
    xhr.onabort = () => {
      cleanup();
      reject(new DOMException('Upload cancelled', 'AbortError'));
    };
    xhr.send(blob);
  });
}

export async function apiUploadChunked(
  siteId: string,
  dir: string,
  file: File,
  onProgress?: (p: ChunkUploadProgress) => void,
  signal?: AbortSignal
): Promise<{ completed: boolean; path: string; received: number }> {
  const CHUNK_SIZE = 8 * 1024 * 1024;
  const MAX_RETRIES = 5;
  const uploadId = makeUploadId();
  const totalBytes = file.size;
  const totalChunks = Math.max(1, Math.ceil(totalBytes / CHUNK_SIZE));

  const cleanupServerPart = () => {
    const qs = new URLSearchParams({ path: dir, upload_id: uploadId });
    fetch(`/api/sites/${encodeURIComponent(siteId)}/files/upload/chunk?${qs.toString()}`, {
      method: 'DELETE',
      credentials: 'same-origin',
    }).catch(() => {});
  };

  let lastResult: any = { completed: true, path: file.name, received: totalBytes };
  try {
    for (let idx = 0; idx < totalChunks; idx++) {
      if (signal?.aborted) {
        throw new DOMException('Upload cancelled', 'AbortError');
      }
      const offset = idx * CHUNK_SIZE;
      const end = Math.min(totalBytes, offset + CHUNK_SIZE);
      const blob = file.slice(offset, end);
      const isLast = idx === totalChunks - 1;
      const qs = new URLSearchParams({
        path: dir,
        filename: file.name,
        upload_id: uploadId,
        offset: String(offset),
        total_size: String(totalBytes),
        is_last: isLast ? 'true' : 'false',
      });
      const url = `/api/sites/${encodeURIComponent(siteId)}/files/upload/chunk?${qs.toString()}`;

      let attempt = 0;
      while (true) {
        try {
          lastResult = await sendRawChunk(
            url,
            blob,
            (chunkLoaded) => {
              const loadedBytes = Math.min(totalBytes, offset + chunkLoaded);
              const percent = totalBytes > 0 ? Math.min(99, Math.round((loadedBytes / totalBytes) * 100)) : 100;
              onProgress?.({ percent, loadedBytes, totalBytes });
            },
            signal
          );
          break;
        } catch (err: any) {
          if (err?.name === 'AbortError') throw err;
          if (err instanceof ChunkUploadError && err.retryable && attempt < MAX_RETRIES) {
            attempt += 1;
            const percent = totalBytes > 0 ? Math.min(99, Math.round((offset / totalBytes) * 100)) : 0;
            onProgress?.({ percent, loadedBytes: offset, totalBytes, retrying: attempt });
            await sleepWithAbort(Math.min(12_000, attempt * 2000), signal);
            continue;
          }
          throw err;
        }
      }
    }
    onProgress?.({ percent: 100, loadedBytes: totalBytes, totalBytes });
    return lastResult;
  } catch (err) {
    cleanupServerPart();
    throw err;
  }
}
