use std::io::{self, Read, Write};

pub fn read(_: u32, buf: &mut [u8]) -> io::Result<usize> {
    io::stdin().read(buf)
}

pub fn write_all(_: u32, bytes: &[u8]) -> io::Result<()> {
    let mut output = io::stdout().lock();
    output.write_all(bytes)?;
    output.flush()
}
