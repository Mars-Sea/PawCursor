import type { VercelRequest, VercelResponse } from '@vercel/node';
import crypto from 'node:crypto';
import {
  OFFICIAL_STATS_PREFIX,
  fromOfficialStatsRowId,
  isOfficialStatsRowId,
} from './_lib/officialPets.js';
import { getSupabase, isCloudConfigured, rowToApiPet, type DbPetRow } from './_lib/supabase.js';
import { sanitizeSlug } from '../shared/pet.js';
import {
  ALLOWED_GAITS, ALLOWED_NESTS, MAX_PREVIEW_BYTES, MAX_TOML_BYTES,
  decodeBase64Data, isPngOrWebp, tomlUploadError,
} from './_lib/petInput.js';

const MAX_IMAGE_BYTES = 3_500_000;

export default async function handler(req: VercelRequest, res: VercelResponse) {
  res.setHeader('Cache-Control', 'no-store');

  if (req.method === 'GET') {
    const supabase = getSupabase();
    if (!supabase) {
      return res.status(200).json({ cloud: false, pets: [], officialStats: {} });
    }

    const q = typeof req.query.q === 'string' ? req.query.q.trim() : '';
    const kind = typeof req.query.kind === 'string' ? req.query.kind : 'all';
    const sort = typeof req.query.sort === 'string' ? req.query.sort : 'popular';
    const limit = Math.min(Math.max(Number(req.query.limit) || 60, 1), 100);

    let query = supabase
      .from('marketplace_pets')
      .select('*')
      .not('id', 'like', `${OFFICIAL_STATS_PREFIX}%`)
      .limit(limit);
    if (kind === 'rig' || kind === 'sheet') {
      query = query.eq('kind', kind);
    }
    if (q) {
      const safe = q.replace(/[%_,]/g, '');
      if (safe) {
        query = query.or(`name.ilike.%${safe}%,author.ilike.%${safe}%,description.ilike.%${safe}%,slug.ilike.%${safe}%`);
      }
    }
    if (sort === 'newest') {
      query = query.order('created_at', { ascending: false });
    } else if (sort === 'downloads') {
      query = query.order('downloads', { ascending: false }).order('created_at', { ascending: false });
    } else {
      query = query.order('likes', { ascending: false }).order('downloads', { ascending: false });
    }

    const statsQuery = supabase
      .from('marketplace_pets')
      .select('id, likes, downloads')
      .like('id', `${OFFICIAL_STATS_PREFIX}%`);

    const [{ data, error }, { data: statsRows, error: statsError }] = await Promise.all([query, statsQuery]);
    if (error) {
      return res.status(500).json({ error: error.message });
    }
    if (statsError) {
      return res.status(500).json({ error: statsError.message });
    }

    const pets = ((data ?? []) as DbPetRow[]).map(rowToApiPet);
    const officialStats: Record<string, { likes: number; downloads: number }> = {};
    for (const row of (statsRows ?? []) as Array<{ id: string; likes: number; downloads: number }>) {
      if (isOfficialStatsRowId(row.id)) {
        const petId = fromOfficialStatsRowId(row.id);
        officialStats[petId] = {
          likes: Math.max(0, Number(row.likes ?? 0)),
          downloads: Math.max(0, Number(row.downloads ?? 0)),
        };
      }
    }

    res.setHeader('Cache-Control', 'public, s-maxage=60, stale-while-revalidate=300');
    return res.status(200).json({ cloud: true, pets, officialStats });
  }

  if (req.method === 'POST') {
    if (!isCloudConfigured()) {
      return res.status(503).json({
        error: 'Cloud marketplace storage (Supabase) is not configured yet.',
        cloud: false,
      });
    }
    const supabase = getSupabase()!;
    const body = (req.body ?? {}) as Record<string, unknown>;

    const kind = body.kind === 'sheet' ? 'sheet' : 'rig';
    const slug = sanitizeSlug(String(body.slug || body.name || 'pet'));
    const name = String(body.name || '').trim().slice(0, 24);
    const author = String(body.author || 'Community').trim().slice(0, 32) || 'Community';
    const description = String(body.description || '').trim().slice(0, 240);
    const voice = String(body.voice || (kind === 'sheet' ? 'HEY!' : 'MEOW!')).trim().slice(0, 8);
    const nestStyle = ALLOWED_NESTS.has(String(body.nestStyle)) ? String(body.nestStyle) : 'cushion';
    const gait = ALLOWED_GAITS.has(String(body.gait)) ? String(body.gait) : 'step';
    const actionsCount = Math.min(Math.max(Number(body.actionsCount) || 0, 0), 64);

    if (!name) {
      return res.status(400).json({ error: 'Pet name is required (1 to 24 characters).' });
    }

    const id = `${slug}-${crypto.randomBytes(3).toString('hex')}`;
    let tomlText: string | null = null;
    let sheetJson: string | null = null;
    let sheetFilename: string | null = null;
    let sheetUrl: string | null = null;
    let previewUrl: string | null = null;

    if (kind === 'rig') {
      const rawToml = String(body.tomlText || '');
      const error = tomlUploadError(rawToml);
      if (error) return res.status(400).json({ error });
      tomlText = rawToml;
    } else {
      const rawJson = String(body.sheetJson || '');
      const rawImg = String(body.sheetBase64 || '');
      if (!rawJson || Buffer.byteLength(rawJson, 'utf8') > MAX_TOML_BYTES) {
        return res.status(400).json({ error: 'pet.json is missing or exceeds 256 KB.' });
      }
      let parsed: { spritesheetPath?: string };
      try {
        parsed = JSON.parse(rawJson) as { spritesheetPath?: string };
      } catch {
        return res.status(400).json({ error: 'pet.json is not valid JSON.' });
      }
      const imgBuf = decodeBase64Data(rawImg);
      if (imgBuf.length === 0 || imgBuf.length > MAX_IMAGE_BYTES) {
        return res.status(400).json({ error: 'Spritesheet image is missing or exceeds 3.5 MB.' });
      }
      const mime = isPngOrWebp(imgBuf);
      if (!mime) {
        return res.status(400).json({ error: 'Spritesheet must be a valid PNG or WebP image.' });
      }
      const ext = mime === 'image/webp' ? 'webp' : 'png';
      sheetFilename =
        typeof parsed.spritesheetPath === 'string' && !parsed.spritesheetPath.includes('/')
          ? parsed.spritesheetPath
          : `spritesheet.${ext}`;
      const storagePath = `sheets/${id}.${ext}`;
      const upload = await supabase.storage.from('pet-assets').upload(storagePath, imgBuf, {
        contentType: mime,
        upsert: false,
      });
      if (upload.error) {
        return res.status(500).json({ error: `Storage upload failed: ${upload.error.message}` });
      }
      sheetUrl = supabase.storage.from('pet-assets').getPublicUrl(storagePath).data.publicUrl;
      sheetJson = rawJson;
    }

    if (typeof body.previewBase64 === 'string' && body.previewBase64.length > 0) {
      const prevBuf = decodeBase64Data(body.previewBase64);
      const prevMime = isPngOrWebp(prevBuf);
      if (prevMime && prevBuf.length <= MAX_PREVIEW_BYTES) {
        const prevPath = `previews/${id}.png`;
        const up = await supabase.storage.from('pet-assets').upload(prevPath, prevBuf, {
          contentType: prevMime,
          upsert: false,
        });
        if (!up.error) {
          previewUrl = supabase.storage.from('pet-assets').getPublicUrl(prevPath).data.publicUrl;
        }
      }
    }

    const { data, error } = await supabase
      .from('marketplace_pets')
      .insert({
        id,
        slug,
        name,
        author,
        description,
        kind,
        voice,
        nest_style: nestStyle,
        gait,
        actions_count: actionsCount,
        toml_text: tomlText,
        sheet_json: sheetJson,
        sheet_filename: sheetFilename,
        sheet_url: sheetUrl,
        preview_url: previewUrl,
      })
      .select('*')
      .single();

    if (error || !data) {
      return res.status(500).json({ error: error?.message || 'Failed to save pet.' });
    }

    return res.status(201).json({ cloud: true, pet: rowToApiPet(data as DbPetRow) });
  }

  return res.status(405).json({ error: 'Method not allowed' });
}
