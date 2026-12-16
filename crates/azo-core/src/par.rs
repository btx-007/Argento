//! Parallel helpers: multi-threaded with the `std` feature (rayon), sequential otherwise.
//! Filters use these instead of calling rayon directly, so the same code builds for wasm.

/// Rows per work item. Big enough to amortise scheduling, small enough to balance cores.
pub const CHUNK: usize = 16 * 1024;

/// Calls `f(start_index, chunk)` for consecutive chunks of `data`.
pub fn for_each_chunk_mut<T: Send, F>(data: &mut [T], f: F)
where
    F: Fn(usize, &mut [T]) + Sync + Send,
{
    #[cfg(feature = "std")]
    {
        use rayon::prelude::*;
        data.par_chunks_mut(CHUNK)
            .enumerate()
            .for_each(|(i, c)| f(i * CHUNK, c));
    }
    #[cfg(not(feature = "std"))]
    {
        for (i, c) in data.chunks_mut(CHUNK).enumerate() {
            f(i * CHUNK, c);
        }
    }
}

/// Calls `f(y, row)` for every row of a `width`-wide image stored row by row in `data`.
pub fn for_each_row_mut<T: Send, F>(data: &mut [T], width: usize, f: F)
where
    F: Fn(usize, &mut [T]) + Sync + Send,
{
    if width == 0 {
        return;
    }
    #[cfg(feature = "std")]
    {
        use rayon::prelude::*;
        // Group rows so each task has roughly CHUNK elements.
        let rows = (CHUNK / width).max(1);
        data.par_chunks_mut(rows * width)
            .enumerate()
            .for_each(|(i, block)| {
                for (j, row) in block.chunks_mut(width).enumerate() {
                    f(i * rows + j, row);
                }
            });
    }
    #[cfg(not(feature = "std"))]
    {
        for (y, row) in data.chunks_mut(width).enumerate() {
            f(y, row);
        }
    }
}

/// Sum of `f(x)` over `data`, computed in chunks (f64 accumulators for accuracy).
pub fn sum_by<T: Sync, F>(data: &[T], f: F) -> f64
where
    F: Fn(&T) -> f64 + Sync + Send,
{
    #[cfg(feature = "std")]
    {
        use rayon::prelude::*;
        data.par_chunks(CHUNK)
            .map(|c| c.iter().map(&f).sum::<f64>())
            .sum()
    }
    #[cfg(not(feature = "std"))]
    {
        data.iter().map(f).sum()
    }
}
