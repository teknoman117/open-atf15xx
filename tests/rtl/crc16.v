// Mixed design: serial CRC-16 (CCITT polynomial) with a byte counter and a match flag against a
// received checksum shifted in on a second input.
module crc16(input clk, input rst, input en, input din, input cin, output reg ok, output [15:0] crc, output reg [3:0] bytes);
  reg [15:0] r, rxc;
  reg [2:0] bitn;
  wire fb = r[15] ^ din;
  always @(posedge clk)
    if (rst) begin r <= 16'hffff; rxc <= 0; bitn <= 0; bytes <= 0; ok <= 0; end
    else if (en) begin
      r <= {r[14:12], r[11] ^ fb, r[10:5], r[4] ^ fb, r[3:0], fb};
      rxc <= {rxc[14:0], cin};
      bitn <= bitn + 3'd1;
      if (bitn == 3'd7) bytes <= bytes + 4'd1;
      ok <= r == rxc;
    end
  assign crc = r;
endmodule
