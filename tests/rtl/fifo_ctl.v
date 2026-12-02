// Mixed design: control of a 32-entry synchronous FIFO. Read and write pointers, a fill count,
// full and empty flags, and programmable almost-full threshold compare.
module fifo_ctl(input clk, input rst, input push, input pop, input [4:0] thresh, output [4:0] wa, output [4:0] ra, output full, output empty, output reg afull, output reg [5:0] count);
  reg [4:0] wp, rp;
  wire do_push = push && !full;
  wire do_pop = pop && !empty;
  assign full = count[5];
  assign empty = count == 6'd0;
  always @(posedge clk)
    if (rst) begin wp <= 0; rp <= 0; count <= 0; afull <= 0; end
    else begin
      if (do_push) wp <= wp + 5'd1;
      if (do_pop) rp <= rp + 5'd1;
      if (do_push && !do_pop) count <= count + 6'd1;
      if (do_pop && !do_push) count <= count - 6'd1;
      afull <= count >= {1'b0, thresh};
    end
  assign wa = wp;
  assign ra = rp;
endmodule
