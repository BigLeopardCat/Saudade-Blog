import { v1Request } from './v1Adapter';
import type { R2Usage } from '../interface/Setting';

export type UploadTarget = 'local' | 'r2';

function uploadImages(formData: FormData, target?: UploadTarget) {
    if (target) formData.append('target', target);
    return v1Request<string>({
        url: '/api/v1/admin/uploads',
        data: formData,
        method: 'POST',
    });
}

function getR2Usage(opts?: { refresh?: boolean }) {
    return v1Request<R2Usage>({
        url: '/api/v1/admin/images/r2',
        method: 'GET',
        params: opts?.refresh ? { refresh: 1 } : undefined,
    });
}

export { uploadImages, getR2Usage };
