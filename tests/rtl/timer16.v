// Mixed design: 16-bit timer. A 4-bit prescaler, a down counter with a reload register written a
// byte at a time, a compare register with a match output, and an interrupt flag cleared by a write.
module timer16(input clk, input rst, input wr, input [1:0] a, input [7:0] d, output reg out, output reg irq, output [7:0] q);
  reg [3:0] pre;
  reg [15:0] cnt, reload;
  reg [7:0] cmp;
  wire tick = pre == 4'd0;
  always @(posedge clk)
    if (rst) begin pre <= 0; cnt <= 0; reload <= 16'hffff; cmp <= 0; out <= 0; irq <= 0; end
    else begin
      pre <= pre - 4'd1;
      if (wr && a == 2'd0) reload[7:0] <= d;
      if (wr && a == 2'd1) reload[15:8] <= d;
      if (wr && a == 2'd2) cmp <= d;
      if (wr && a == 2'd3) irq <= 0;
      if (tick) begin
        if (cnt == 16'd0) begin cnt <= reload; irq <= 1; out <= 0; end
        else begin
          cnt <= cnt - 16'd1;
          if (cnt[15:8] == cmp) out <= 1;
        end
      end
    end
  assign q = cnt[7:0];
endmodule
