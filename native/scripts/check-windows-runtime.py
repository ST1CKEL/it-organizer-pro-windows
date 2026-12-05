"""Reject a Rust Windows package that relies on an unbundled Visual C++ runtime."""
import pathlib,re,struct,sys

def imports(path):
    data=pathlib.Path(path).read_bytes()
    if data[:2]!=b'MZ':raise ValueError('Not a PE executable')
    pe=struct.unpack_from('<I',data,0x3c)[0]
    if data[pe:pe+4]!=b'PE\0\0':raise ValueError('Invalid PE signature')
    if struct.unpack_from('<H',data,pe+4)[0]!=0x8664:raise ValueError('Expected Windows x64')
    optional=pe+24
    if struct.unpack_from('<H',data,optional)[0]!=0x20b:raise ValueError('Expected PE32+')
    count=struct.unpack_from('<H',data,pe+6)[0]
    sections=optional+struct.unpack_from('<H',data,pe+20)[0]
    def offset(rva):
        for index in range(count):
            virtual_size,virtual_address,size,pointer=struct.unpack_from('<IIII',data,sections+index*40+8)
            if virtual_address<=rva<virtual_address+max(virtual_size,size):return pointer+rva-virtual_address
        raise ValueError('Unmapped PE address')
    directory=struct.unpack_from('<I',data,optional+120)[0]
    if not directory:return []
    position=offset(directory);result=[]
    while any(data[position:position+20]):
        name=offset(struct.unpack_from('<I',data,position+12)[0]);end=data.index(b'\0',name)
        result.append(data[name:end].decode('ascii'));position+=20
    return result

if __name__=='__main__':
    for path in sys.argv[1:]:
        names=imports(path)
        external=[name for name in names if re.match(r'(?:vcruntime|msvcp)\d',name,re.I)]
        if external:raise SystemExit(f'{path}: unbundled runtime dependency: {", ".join(external)}')
        print('PASS portable Windows runtime:',pathlib.Path(path).name)
