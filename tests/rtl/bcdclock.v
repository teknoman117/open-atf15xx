// Mixed design: minutes-and-seconds BCD clock with a multiplexed seven-segment display. Four BCD
// digit counters with carries, a scan counter, a digit mux and the segment decoder.
module bcdclock(input clk, input rst, input tick, output reg [6:0] seg, output reg [3:0] an);
  reg [3:0] s0, m0;
  reg [2:0] s1, m1;
  reg [1:0] scan;
  reg [3:0] dig;
  wire c0 = tick && s0 == 4'd9;
  wire c1 = c0 && s1 == 3'd5;
  wire c2 = c1 && m0 == 4'd9;
  always @* case (scan)
    2'd0: dig = s0;
    2'd1: dig = {1'b0, s1};
    2'd2: dig = m0;
    default: dig = {1'b0, m1};
  endcase
  always @(posedge clk)
    if (rst) begin s0 <= 0; s1 <= 0; m0 <= 0; m1 <= 0; scan <= 0; seg <= 0; an <= 0; end
    else begin
      if (tick) s0 <= c0 ? 4'd0 : s0 + 4'd1;
      if (c0) s1 <= c1 ? 3'd0 : s1 + 3'd1;
      if (c1) m0 <= c2 ? 4'd0 : m0 + 4'd1;
      if (c2) m1 <= (m1 == 3'd5) ? 3'd0 : m1 + 3'd1;
      scan <= scan + 2'd1;
      an <= 4'b0001 << scan;
      case (dig)
        4'd0: seg <= 7'b0111111; 4'd1: seg <= 7'b0000110; 4'd2: seg <= 7'b1011011; 4'd3: seg <= 7'b1001111;
        4'd4: seg <= 7'b1100110; 4'd5: seg <= 7'b1101101; 4'd6: seg <= 7'b1111101; 4'd7: seg <= 7'b0000111;
        4'd8: seg <= 7'b1111111; 4'd9: seg <= 7'b1101111; default: seg <= 7'b0000000;
      endcase
    end
endmodule
