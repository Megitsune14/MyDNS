const HEADER_LEN: usize = 12;
const ANSWER: [u8; 4] = [192, 0, 2, 1];

pub fn query(id: u16, name: &str) -> Vec<u8> {
    let mut packet = Vec::with_capacity(HEADER_LEN + name.len() + 6);
    packet.extend_from_slice(&id.to_be_bytes());
    packet.extend_from_slice(&[0x01, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in name.split('.') {
        packet.push(label.len() as u8);
        packet.extend_from_slice(label.as_bytes());
    }
    packet.extend_from_slice(&[0, 0, 1, 0, 1]);
    packet
}

fn question_end(packet: &[u8]) -> Option<usize> {
    let mut offset = HEADER_LEN;
    loop {
        match usize::from(*packet.get(offset)?) {
            0 => return Some(offset + 5),
            len => offset += len + 1,
        }
    }
}

pub fn question(packet: &[u8]) -> Option<&[u8]> {
    packet.get(HEADER_LEN..question_end(packet)?)
}

pub fn id(packet: &[u8]) -> Option<u16> {
    packet.first_chunk().map(|id| u16::from_be_bytes(*id))
}

pub fn address(response: &[u8]) -> Option<[u8; 4]> {
    let answers = u16::from_be_bytes([*response.get(6)?, *response.get(7)?]);
    if answers == 0 {
        return None;
    }
    let mut offset = question_end(response)?;
    if *response.get(offset)? >= 0xc0 {
        offset += 2;
    } else {
        while *response.get(offset)? != 0 {
            offset += usize::from(response[offset]) + 1;
        }
        offset += 1;
    }
    response.get(offset + 10..offset + 14)?.try_into().ok()
}

pub fn answer(query: &[u8]) -> Option<Vec<u8>> {
    let end = question_end(query)?;
    let mut response = query.get(..end)?.to_vec();
    response[2] = 0x81;
    response[3] = 0x80;
    response[6..HEADER_LEN].copy_from_slice(&[0, 1, 0, 0, 0, 0]);
    response.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 1, 44, 0, 4]);
    response.extend_from_slice(&ANSWER);
    Some(response)
}

pub fn is_expected(response: &[u8], blocked: bool) -> bool {
    address(response) == Some(if blocked { [0; 4] } else { ANSWER })
}
