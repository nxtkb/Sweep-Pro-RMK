"""Read only the last 12 panel timings on a USB-connected R47 left half."""
import ctypes as c
import ctypes.util
import struct

def decode(packet):
    if packet == bytes(32):
        return None
    magic, seq, partial, ok, queue, draw, prep, busy, total = struct.unpack('<4sIBB2x5I', packet)
    if magic != b'R47D' or partial > 1 or ok > 1:
        raise ValueError('Unexpected timing report')
    return seq, ('partial' if partial else 'full'), ('OK' if ok else 'error'), queue, draw, prep, busy, total

def read_history():
    lib = c.CDLL(c.util.find_library('usb-1.0') or '/opt/homebrew/lib/libusb-1.0.dylib')
    p = c.c_void_p
    lib.libusb_open_device_with_vid_pid.restype = p
    lib.libusb_control_transfer.argtypes = [p,c.c_uint8,c.c_uint8,c.c_uint16,c.c_uint16,p,c.c_uint16,c.c_uint]
    if lib.libusb_init(None) != 0:
        raise SystemExit('Could not initialize libusb')
    h = p(lib.libusb_open_device_with_vid_pid(None,0x1d50,0x615e))
    try:
        if not h:
            raise SystemExit('USB left half unavailable')
        def read(value,length):
            buf = c.create_string_buffer(length)
            n = lib.libusb_control_transfer(h,0xc0,0xb5,value,0x584e,buf,length,500)
            if n == -9:
                raise SystemExit('Timing report not supported on this firmware')
            if n != length:
                raise SystemExit(f'USB read returned {n}, expected {length}')
            return buf.raw
        status = read(5,5)
        if status[:4] != b'EPD1':
            raise SystemExit('Unrecognized device')
        print('EPD1',status[4])
        samples = [decode(read(0x4700+i,32)) for i in range(12)]
        print('seq mode status queue_ms draw_ms prepare_ms busy_ms total_ms')
        for sample in sorted(s for s in samples if s):
            print(*sample)
    finally:
        if h:
            lib.libusb_close(h)
        lib.libusb_exit(None)

if __name__ == '__main__':
    read_history()
