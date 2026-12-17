/// Chunk meshes of one sync by chunk and shape hash, before they are
/// placed. A chunk whose shape was already built (a linked copy in the same
/// turn) is cloned instead of meshed again.
#[derive(Default)]
pub(crate) struct ShapedMeshes {
    built: HashMap<((i32, i32, i32), u64), Mesh>,
}

impl ShapedMeshes {
    pub(crate) fn get(
        &mut self,
        key: (i32, i32, i32),
        shape: Option<u64>,
        build: impl FnOnce() -> Mesh,
    ) -> Mesh {
        let Some(shape) = shape else {
            return build();
        };
        self.built.entry((key, shape)).or_insert_with(build).clone()
    }
}

/// The chunks built for the viewport, per object, each with the hash it
/// was built from and its mesh, `None` when it has no faces. A chunk whose
/// hash is unchanged is not built again, empty or not.
pub(crate) struct KeptChunks<T> {
    objects: HashMap<usize, HashMap<ChunkKey, (u64, Option<T>)>>,
}

type ChunkKey = (i32, i32, i32);

impl<T> Default for KeptChunks<T> {
    fn default() -> Self {
        Self {
            objects: HashMap::new(),
        }
    }
}

impl<T> KeptChunks<T> {
    /// The chunks of object `index` to build again for these hashes.
    pub(crate) fn dirty(
        &self,
        index: usize,
        next: &HashMap<(i32, i32, i32), u64>,
    ) -> Vec<(i32, i32, i32)> {
        let previous: HashMap<(i32, i32, i32), u64> = self
            .objects
            .get(&index)
            .map(|kept| kept.iter().map(|(key, (hash, _))| (*key, *hash)).collect())
            .unwrap_or_default();
        mesh::dirty_chunks(&previous, next)
    }

    pub(crate) fn put(&mut self, index: usize, key: (i32, i32, i32), hash: u64, built: Option<T>) {
        self.objects
            .entry(index)
            .or_default()
            .insert(key, (hash, built));
    }

    pub(crate) fn remove(&mut self, index: usize, key: (i32, i32, i32)) {
        if let Some(kept) = self.objects.get_mut(&index) {
            kept.remove(&key);
        }
    }

    /// Keep only the objects `keep` accepts.
    pub(crate) fn retain(&mut self, keep: impl Fn(usize) -> bool) {
        self.objects.retain(|index, _| keep(*index));
    }

    pub(crate) fn meshes(&self) -> impl Iterator<Item = &T> {
        self.objects
            .values()
            .flat_map(|kept| kept.values())
            .filter_map(|(_, built)| built.as_ref())
    }

    #[cfg(test)]
    pub(crate) fn built(&self) -> HashMap<(usize, ChunkKey), Option<&T>> {
        self.objects
            .iter()
            .flat_map(|(index, kept)| {
                kept.iter()
                    .map(move |(key, (_, built))| ((*index, *key), built.as_ref()))
            })
            .collect()
    }
}
