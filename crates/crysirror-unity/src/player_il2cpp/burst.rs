// SPDX-License-Identifier: MPL-2.0
//! IL2CPP has a separate address space. Neither the CLR's domain-storage
//! handles nor a host function pointer may be returned to a guest caller.
use super::engine_calls::GuestBridge;
use crysirror_guest_x64::{Machine, Out, Res, Stop, il2cpp::Outcome};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

const SERVICE: &str = "Unity.Burst.LowLevel.BurstCompilerService";
const MAX_BYTES: u64 = 128 << 20;

#[derive(Default)]
struct Statics {
    entries: HashMap<[u64; 2], (u32, u32, u64)>,
    bytes: u64,
}

impl Statics {
    fn get(&mut self, m: &mut Machine, key: [u64; 2], size: u32, align: u32) -> Res<u64> {
        let align = if align == 0 { 4 } else { align };
        if size == 0 || !align.is_power_of_two() {
            return Ok(0);
        }
        if let Some(&(s, a, ptr)) = self.entries.get(&key) {
            return Ok(if (s, a) == (size, align) { ptr } else { 0 });
        }
        let mask = u64::from(align) - 1;
        let len = u64::from(size) + mask;
        if len > MAX_BYTES - self.bytes || self.entries.len() >= 65536 {
            return Err(Stop::Error("Burst shared-static budget exhausted".into()));
        }
        let ptr = (m.alloc(len)? + mask) & !mask;
        self.entries.insert(key, (size, align, ptr));
        self.bytes += len;
        Ok(ptr)
    }
}

// Windows 2021.3.33f1: 0x29b400 allocates a request number before
// resolving Delegate.Method (0x29b2a0). The lookup at 0x29bd90 returns
// null for an unknown or unpublished request. Report absence of the Burst
// compiler explicitly. Never publish the IL2CPP method as a Burst entry:
// the guest uses the presence of a result to choose its execution ABI.
#[derive(Default)]
struct Requests {
    next: u32,
    published: HashMap<u32, u64>,
}

impl Requests {
    fn submit(&mut self) -> Res<u32> {
        let id = self.next;
        self.next = id
            .checked_add(1)
            .ok_or_else(|| Stop::Error("Burst request IDs exhausted".into()))?;
        Ok(id)
    }
    fn lookup(&self, id: u32) -> u64 {
        self.published.get(&id).copied().unwrap_or(0)
    }
}

pub(super) fn install(bridge: &GuestBridge) -> Res<()> {
    if !bridge.metadata.name_to_class.contains_key(SERVICE) {
        return Ok(());
    }
    let memory = Rc::new(RefCell::new(Statics::default()));
    for (sig, halves) in [
        (
            "GetOrCreateSharedMemory(UnityEngine.Hash128&,System.UInt32,System.UInt32)",
            false,
        ),
        (
            "GetOrCreateSharedMemory(System.Int64,System.Int64,System.UInt32,System.UInt32)",
            true,
        ),
    ] {
        let memory = memory.clone();
        bridge.register_custom(
            &format!("{SERVICE}::{sig}"),
            Rc::new(move |b| {
                let mut m = b.machine.borrow_mut();
                let first = m.arg(0)?;
                let (key, i) = if halves {
                    ([first, m.arg(1)?], 2)
                } else {
                    let hi = first
                        .checked_add(8)
                        .ok_or_else(|| Stop::Error("invalid Burst key".into()))?;
                    ([m.r64(first)?, m.r64(hi)?], 1)
                };
                let size = m.arg(i)? as u32;
                let align = m.arg(i + 1)? as u32;
                Ok(Out::Ret(memory.borrow_mut().get(&mut m, key, size, align)?))
            }),
        )?;
    }
    let requests = Rc::new(RefCell::new(Requests::default()));
    let queue = requests.clone();
    bridge.register_custom(&format!("{SERVICE}::CompileAsyncDelegateMethod(System.Object,System.String)"), Rc::new(move |b| {
        let (object,getter) = {
            let mut m = b.machine.borrow_mut();
            let object = m.arg(0)?;
            let options = m.arg(1)?;
            if options != 0 { b.guest.string(&mut m,options)?; }
            let getter = if object == 0 { None } else {
                let class = b.guest.class_of(&mut m,object)?;
                b.guest.method_in_hierarchy(&mut m,class,"get_Method",0)?
            };
            (object,getter)
        };
        let id = queue.borrow_mut().submit()?;
        match getter {
            None => b.engine.warn("Burst compilation requires a delegate"),
            Some(get) => match b.invoke_guest_reentrant(get,object,&[])? {
                Outcome::Returned(0) | Outcome::Threw { .. } => b.engine.warn("Burst cannot resolve the delegate target"),
                Outcome::Returned(_) => b.engine.warn("Burst compiler unavailable in the IL2CPP guest. No compiled entry published."),
            }
        }
        Ok(Out::Ret(id as u64))
    }))?;
    bridge.register_custom(
        &format!("{SERVICE}::GetAsyncCompiledAsyncDelegateMethod(System.Int32)"),
        Rc::new(move |b| {
            let id = b.machine.borrow_mut().arg(0)? as u32;
            Ok(Out::Ret(requests.borrow().lookup(id)))
        }),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crysirror_guest_x64::{Files, Stat};
    use std::sync::Arc;
    struct Empty;
    impl Files for Empty {
        fn read(&self, _: &str) -> Option<Arc<Vec<u8>>> {
            None
        }
        fn stat(&self, _: &str) -> Option<Stat> {
            None
        }
    }
    #[test]
    fn guest_static_reuses_guest_bytes_and_rejects_incompatible_layouts() {
        let mut m = Machine::new(Box::new(Empty), false).unwrap();
        let mut s = Statics::default();
        let key = [1, 2];
        let ptr = s.get(&mut m, key, 12, 128).unwrap();
        assert!(ptr != 0 && ptr % 128 == 0);
        assert_eq!(m.read(ptr, 12).unwrap(), vec![0; 12]);
        m.w32(ptr + 8, 42).unwrap();
        assert_eq!(s.get(&mut m, key, 12, 128).unwrap(), ptr);
        assert_eq!(m.r32(ptr + 8).unwrap(), 42);
        assert_eq!(s.get(&mut m, key, 8, 128).unwrap(), 0);
        assert_eq!(s.get(&mut m, key, 12, 32).unwrap(), 0);
        let other = s.get(&mut m, [1, 3], 12, 0).unwrap();
        assert_ne!(ptr, other);
        assert_eq!(s.get(&mut m, [1, 3], 12, 4).unwrap(), other);
        assert!(s.get(&mut m, [1, 4], u32::MAX, 16).is_err());
    }
    #[test]
    fn burst_requests_are_distinct_and_unpublished_entries_are_null() {
        let mut r = Requests::default();
        let a = r.submit().unwrap();
        let b = r.submit().unwrap();
        assert_ne!(a, b);
        assert_eq!(r.lookup(a), 0);
        assert_eq!(r.lookup(999), 0);
        r.published.insert(b, 0x1234);
        assert_eq!(r.lookup(b), 0x1234);
        assert_eq!(r.lookup(a), 0);
    }
}
